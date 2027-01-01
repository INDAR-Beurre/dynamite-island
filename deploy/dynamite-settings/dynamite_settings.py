#!/usr/bin/env python3
"""Dynamite Settings, the control panel for the Dynamite island.

Python 3, GTK 4 and libadwaita, no build step. Changes save themselves and
the running island follows at once. Previews come from the island's own
program (`dynamite-rust render`), colours from the theme it writes for GTK.
"""

import hashlib
import json
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import threading
import time
import warnings
from collections import OrderedDict
from concurrent.futures import ThreadPoolExecutor

warnings.filterwarnings("ignore", message=".*is deprecated", category=DeprecationWarning)

import gi

try:
    gi.require_version("Gtk", "4.0")
    gi.require_version("Adw", "1")
    from gi.repository import (Adw, Gdk, GdkPixbuf, Gio, GLib, GObject,  # noqa: E402
                               Graphene, Gsk, Gtk, Pango)
except (ValueError, ImportError):
    sys.exit("Dynamite Settings needs GTK 4 and libadwaita. On Arch: sudo pacman -S libadwaita python-gobject")

APP_VERSION = "3.0"
HOME = os.path.expanduser("~")
XDG_CONFIG = GLib.get_user_config_dir()

ISLAND_BIN = os.path.join(HOME, ".local", "share", "dynamite-island", "dynamite-rust")
ISLAND_SOCK = os.path.join(
    os.environ.get("XDG_RUNTIME_DIR", "/run/user/1000"), "dynamite-rust.sock"
)
CONFIG_DIR = os.path.join(XDG_CONFIG, "dynamite-rust")
CONFIG_PATH = os.path.join(CONFIG_DIR, "config.conf")
LIB_IMAGES = os.path.join(CONFIG_DIR, "library", "images")
LIB_THEMES = os.path.join(CONFIG_DIR, "library", "themes.json")

BIND_PATH = os.path.join(HOME, ".config", "mango", "bind.conf")
DICT_KEY_PATH = os.path.join(
    os.environ.get("XDG_CONFIG_HOME", os.path.join(HOME, ".config")),
    "static-dictation", "gemini_api_key",
)
DICT_BIN = os.path.join(HOME, "rust-island-build", "tools", "dictation",
                        "target", "release", "static-dictation")
DICT_SUPERVISOR = os.path.join(HOME, "rust-island-build", "tools", "dictation",
                               "scripts", "dictation_supervisor.sh")
DICT_PROC = "tools/dictation/target/release/static-dictation"

CAFFEINE_STATUS_FILE = os.path.join(
    os.environ.get("XDG_RUNTIME_DIR", "/run/user/1000"),
    "dynamite-caffeine8.status",
)

# ---------------------------------------------------------------- config
# key -> (kind, default, min, max, step)
KEYS = {
    "notch_mode": ("bool", 0, None, None, None),
    "bar_height": ("int", 28, 18, 80, 1),
    "collapsed_width": ("int", 76, 40, 600, 1),
    "expanded_height": ("int", 150, 60, 800, 1),
    "gap_top": ("int", 3, 0, 200, 1),
    "inner_padding": ("int", 14, 0, 64, 1),
    "anim_ms": ("int", 160, 0, 1000, 10),
    "hover_open": ("bool", 1, None, None, None),
    "scroll_cycle": ("bool", 1, None, None, None),
    "clock_24h": ("bool", 1, None, None, None),
    "menu_dwell_sec": ("int", 12, 0, 120, 1),
    "motion_energy": ("int", 50, 0, 100, 5),
    "lock_dim": ("int", 52, 0, 88, 1),
    "lock_clock_size": ("int", 196, 112, 280, 4),
    "lock_show_date": ("bool", 1, None, None, None),
    "lock_show_hint": ("bool", 1, None, None, None),
}
KEY_ORDER = list(KEYS)
# String keys the island understands (empty value = "use the island's own default").
STR_DEFAULTS = {"hover_state": "controlcenter", "theme": "", "wallpaper": "", "style": ""}
# Ids of `src/styles/`; the island treats a missing or unknown one as Classic.
STYLES = [
    ("", "Classic"), ("solid", "Solid"), ("pixel", "Pixel"),
    ("paper", "Paper"), ("manga", "Manga"), ("orbit", "Orbit"),
]
HOVER_STATES = [
    ("controlcenter", "Control center"), ("launcher", "Launcher"),
    ("music", "Music"), ("calendar", "Calendar"),
    ("wallpaper", "Wallpapers"), ("themes", "Themes"), ("power", "Power"),
    ("clipboard", "Clipboard"), ("notifications", "Notifications"),
    ("dictation", "Dictation"), ("collapsed", "Nothing (stay closed)"),
]
DEFAULTS = {k: spec[1] for k, spec in KEYS.items()}
DEFAULTS.update(STR_DEFAULTS)


def load_config():
    """dict of all known values (defaults filled) + unknown keys kept verbatim."""
    values = dict(DEFAULTS)
    unknown = {}
    try:
        with open(CONFIG_PATH, encoding="utf-8") as fh:
            for line in fh:
                line = line.strip()
                if not line or line.startswith("#") or "=" not in line:
                    continue
                key, _, raw = line.partition("=")
                key, raw = key.strip(), raw.strip()
                if key in KEYS:
                    kind = KEYS[key][0]
                    try:
                        values[key] = int(raw) if kind == "int" else (raw in ("1", "true"))
                    except ValueError:
                        pass
                elif key in STR_DEFAULTS:
                    values[key] = raw
                else:
                    unknown[key] = raw
    except FileNotFoundError:
        pass
    return values, unknown


def save_config(values, unknown):
    os.makedirs(CONFIG_DIR, exist_ok=True)
    lines = ["# dynamite-rust island configuration (edited by Dynamite Settings)"]
    for key in KEY_ORDER:
        kind = KEYS[key][0]
        val = values[key]
        lines.append(f"{key}={int(val) if kind == 'int' else (1 if val else 0)}")
    for key in STR_DEFAULTS:
        if values.get(key):  # empty = leave it to the island's own default
            lines.append(f"{key}={values[key]}")
    for key, raw in unknown.items():
        lines.append(f"{key}={raw}")
    # Atomic replacement keeps the live daemon from ever observing a
    # half-written config. Unknown keys are preserved verbatim by callers.
    tmp = f"{CONFIG_PATH}.tmp-{os.getpid()}"
    try:
        with open(tmp, "w", encoding="utf-8") as fh:
            fh.write("\n".join(lines) + "\n")
            fh.flush()
            os.fsync(fh.fileno())
        os.replace(tmp, CONFIG_PATH)
    finally:
        try:
            os.unlink(tmp)
        except FileNotFoundError:
            pass

def poke_reload():
    """Ask the running island to reload its config. Silent if not running."""
    if os.path.exists(ISLAND_SOCK):
        subprocess.run([ISLAND_BIN, "reload"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                       timeout=3, check=False)


def island_running():
    return os.path.exists(ISLAND_SOCK)


# ------------------------------------------------------- caffeine8 session
def caffeine8_status():
    """Read the daemon's actual session-only lid inhibitor state."""
    if not island_running():
        return "off"
    try:
        with open(CAFFEINE_STATUS_FILE, encoding="utf-8") as fh:
            value = fh.read().strip()
        return value if value in ("off", "starting", "on", "unavailable") else "off"
    except OSError:
        return "off"


def caffeine8_active():
    return caffeine8_status() == "on"


def set_caffeine8(on):
    """Request an idempotent change from the running daemon (never sudo).

    The daemon owns a session-scoped elogind + compositor idle inhibitor.
    Turning it off simply drops that lease, restoring the exact prior lid
    and sleep policy without touching any system configuration.
    """
    if not island_running():
        return "off"
    word = "caffeine8-on" if on else "caffeine8-off"
    try:
        subprocess.run([ISLAND_BIN, word], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, timeout=3, check=False)
    except (OSError, subprocess.SubprocessError):
        return caffeine8_status()
    wanted = "on" if on else "off"
    for _ in range(20):
        current = caffeine8_status()
        if current == wanted or current == "unavailable":
            return current
        time.sleep(0.1)
    return caffeine8_status()


def caffeinate_active():
    return caffeine8_active()


def set_caffeinate(on):
    return set_caffeine8(on) == "on"


# ---------------------------------------------------------------- dictation
def dictation_running():
    return subprocess.run(["pgrep", "-f", DICT_PROC],
                          capture_output=True).returncode == 0


def dictation_supervisor_running():
    return subprocess.run(["pgrep", "-f", "dictation_supervisor.sh"],
                          capture_output=True).returncode == 0


def restart_dictation_binary():
    """Kill the binary; the supervisor brings it back in ~1 s."""
    subprocess.run(["pkill", "-f", DICT_PROC], capture_output=True, check=False)
    start_dictation_service()


def start_dictation_service():
    if dictation_supervisor_running() or dictation_running():
        return
    cmd = ["nohup", "bash", DICT_SUPERVISOR] if os.path.exists(DICT_SUPERVISOR) \
        else ["nohup", DICT_BIN]
    subprocess.Popen(cmd, stdin=subprocess.DEVNULL,
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                     start_new_session=True)


def read_api_key():
    try:
        with open(DICT_KEY_PATH, encoding="utf-8") as fh:
            return fh.read().strip()
    except FileNotFoundError:
        return ""


def api_key_info():
    try:
        mode = stat.S_IMODE(os.stat(DICT_KEY_PATH).st_mode)
        return f"Key stored ({len(read_api_key())} characters, permissions {mode:03o})"
    except FileNotFoundError:
        return "No key stored yet — dictation cannot transcribe until one is added."


def save_api_key(key):
    os.makedirs(os.path.dirname(DICT_KEY_PATH), exist_ok=True)
    with open(DICT_KEY_PATH, "w", encoding="utf-8") as fh:
        fh.write(key + "\n")
    os.chmod(DICT_KEY_PATH, stat.S_IRUSR | stat.S_IWUSR)  # 600


def clear_api_key():
    try:
        os.remove(DICT_KEY_PATH)
        return True
    except FileNotFoundError:
        return False


# ---------------------------------------------------------------- keybindings
MODS = {"SUPER", "CTRL", "ALT", "SHIFT"}
ACTIONS = [
    ("launcher", "Quick launcher"), ("clipboard", "Clipboard history"),
    ("music", "Music"), ("controlcenter", "Control center"),
    ("calendar", "Calendar"), ("displays", "Displays"),
    ("wallpaper", "Wallpapers"), ("themes", "Themes"),
    ("power", "Power"), ("notifications", "Notifications"),
    ("dictation", "Dictation"), ("lockscreen", "Lock screen"),
    ("collapsed", "Close the island"), ("reload", "Reload island settings"),
]
ACTION_CMD = {w: f"{ISLAND_BIN} {w}" for w, _ in ACTIONS}
FRIENDLY = {
    "launcher": "Quick launcher", "clipboard": "Clipboard history",
    "lockscreen": "Lock screen", "music": "Music", "themes": "Themes",
    "wallpaper": "Wallpapers", "controlcenter": "Control center",
    "calendar": "Calendar", "power": "Power", "notifications": "Notifications",
    "displays": "Displays", "foot": "Terminal", "waterfox": "Web browser",
    "keyguard": "Password manager (Bitwarden)", "wlogout": "Log out / power menu",
    "swaylock": "Lock screen (swaylock)", "swaync-client": "Hide/show notifications",
    "nautilus": "File browser", "yazi": "File browser (yazi)",
    "nano": "Text editor", "btop": "System monitor", "screenshot.sh": "Screenshot",
    "volume.sh": "Volume", "brightness.sh": "Brightness", "magpie-gui": "Magpie chat",
}
KEY_PRETTY = {"space": "Space", "btn_left": "left click",
              "btn_right": "right click", "btn_middle": "middle click"}


def is_dynamite_line(line):
    return line.startswith("bind=") and "dynamite-rust" in line


def parse_dynamite_lines():
    """[{'combo': 'SUPER+M', 'cmd': '/path spawn args minus the verb', 'raw'}...].

    A dynamite bind line is  bind=<mods>,<key>,spawn,<command>.
    """
    rows = []
    try:
        with open(BIND_PATH, encoding="utf-8") as fh:
            for line in fh.read().splitlines():
                if not is_dynamite_line(line):
                    continue
                fields = line[len("bind="):].split(",")  # mods, key, spawn, cmd...
                mods = fields[0] if len(fields) > 0 else "none"
                key = fields[1] if len(fields) > 1 else ""
                combo = f"{mods}+{key}" if mods != "none" else key
                cmd = ",".join(fields[3:])
                rows.append({"combo": combo, "cmd": cmd, "raw": line})
    except FileNotFoundError:
        pass
    return rows


def parse_all_shortcuts():
    """[(keycap_label, description)] for every bind / mouse / gesture line."""
    rows = []
    try:
        with open(BIND_PATH, encoding="utf-8") as fh:
            lines = fh.read().splitlines()
    except FileNotFoundError:
        return rows
    for line in lines:
        for prefix in ("bind=", "mousebind=", "gesturebind="):
            if not line.startswith(prefix):
                continue
            fields = line[len(prefix):].split(",")
            combo = fields[0] if fields else "none"
            rest = fields[1:]
            if combo == "none" and rest:
                keycap = KEY_PRETTY.get(rest[0], rest[0])
                rest = rest[1:]
            else:
                mods = pretty_combo(combo)
                keycap = f"{mods} + {KEY_PRETTY.get(rest[0], rest[0])}" if rest else mods
            desc = " ".join(rest)
            spawn = desc.split(" ")
            if spawn and spawn[0] == "spawn" and len(spawn) > 1:
                target = os.path.basename(spawn[1])
                if target == "dynamite-rust":
                    word = spawn[2].strip() if len(spawn) > 2 else ""
                    desc = FRIENDLY.get(word, desc)
                else:
                    desc = FRIENDLY.get(target, " ".join(spawn[1:]))
            rows.append((keycap, desc))
    return rows


def pretty_combo(combo):
    name = {"SUPER": "Super", "CTRL": "Ctrl", "ALT": "Alt", "SHIFT": "Shift"}
    return " + ".join(name.get(p, p) for p in combo.split("+") if p.upper() != "NONE")


def norm_combo(text):
    """'SUPER + M' -> 'SUPER,M' ; 'M' -> 'none,M' ; None when unparseable."""
    parts = [p.strip() for p in text.split("+") if p.strip()]
    mods, keys = [], []
    for p in parts:
        up = p.upper()
        if up in MODS:
            mods.append(up)
        elif up == "NONE":
            pass
        else:
            keys.append(p)
    if not keys:
        return None
    return ("+".join(mods) if mods else "none") + "," + keys[0]


MANAGED_HEADER = "# Dynamite shortcuts (managed by Dynamite Settings)"


def is_managed_line(line):
    """A line the managed block owns: a dynamite bind or its header."""
    return is_dynamite_line(line) or line.startswith(MANAGED_HEADER)
def build_shortcuts(rows):
    out = [MANAGED_HEADER]
    for row in rows:
        line = norm_combo(row["combo"])
        if line is None or not row["cmd"].strip():
            continue
        out.append(f"bind={line},spawn,{row['cmd'].strip()}")
    return out


def save_shortcuts(rows):
    """Rewrite bind.conf, preserving every unrelated line; validate with mango -p."""
    try:
        with open(BIND_PATH, encoding="utf-8") as fh:
            lines = fh.read().splitlines()
    except FileNotFoundError:
        return "bind.conf not found — nothing saved."
    anchor = next((i for i, l in enumerate(lines) if is_managed_line(l)), len(lines))
    others = [l for l in lines if not is_managed_line(l)]
    new = others[:anchor] + build_shortcuts(rows) + others[anchor:]
    content = "\n".join(new) + "\n"

    mango = shutil.which("mango")
    tmp = tempfile.NamedTemporaryFile(
        mode="w", suffix=".conf", dir=os.path.dirname(BIND_PATH),
        delete=False, encoding="utf-8")
    tmp.write(content)
    tmp.close()
    if mango:
        r = subprocess.run([mango, "-c", tmp.name, "-p"],
                           capture_output=True, text=True, timeout=10, check=False)
        if r.returncode != 0:
            os.unlink(tmp.name)
            detail = (r.stderr or r.stdout).strip().splitlines()
            return (f"mango rejected the new config ({detail[0] if detail else 'unknown'}) "
                    "— nothing was changed.")
    shutil.copyfile(tmp.name, BIND_PATH)
    os.chmod(BIND_PATH, stat.S_IRUSR | stat.S_IWUSR | stat.S_IRGRP | stat.S_IROTH)  # 644
    os.unlink(tmp.name)
    return ("Saved — bind.conf updated"
            + ("" if mango else " (mango not found; validation skipped)."))


# ---------------------------------------------------------------- live changes
def update_config(changes):
    """Write only `changes`; everything else stays as it is on disk now.

    The island writes the same file (theme, wallpaper, style), so what this
    window read earlier must never be written back over it.
    """
    values, unknown = load_config()
    values.update(changes)
    save_config(values, unknown)


def island_command(*words):
    """Tell the running island something. True if it was delivered."""
    if not island_running():
        return False
    try:
        return subprocess.run([ISLAND_BIN, *words], stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, timeout=3,
                              check=False).returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False


def parse_pictures(data):
    """`dynamite-rust render` output -> {name: (width, height, bgra bytes)}."""
    out, i = {}, 0
    while i < len(data):
        end = data.index(b"\n", i)
        name, w, h = data[i:end].decode().split()
        w, h, i = int(w), int(h), end + 1
        out[name] = (w, h, data[i:i + w * h * 4])
        if len(out[name][2]) != w * h * 4:
            raise ValueError(f"{name} is cut short")
        i += w * h * 4
    return out


def nice_name(ident):
    return ident.replace("-", " ").replace("_", " ").strip().capitalize()


def load_themes():
    """[(id, name, colours, wallpapers)] from the island's library."""
    try:
        with open(LIB_THEMES, encoding="utf-8") as fh:
            themes = json.load(fh)["themes"]
    except (OSError, ValueError, KeyError):
        return []
    return [(k, nice_name(k), list(v.get("palette", [])), list(v.get("wallpapers", [])))
            for k, v in themes.items() if k not in ("auto", "obsidian")]


def combo_parts(combo):
    """'SUPER+SHIFT+m' -> ['Super', 'Shift', 'M'], for keycaps."""
    names = {"SUPER": "Super", "CTRL": "Ctrl", "ALT": "Alt", "SHIFT": "Shift"}
    parts = []
    for p in (p.strip() for p in combo.split("+")):
        if not p or p.upper() == "NONE":
            continue
        name = names.get(p.upper()) or KEY_PRETTY.get(p)
        parts.append(name or (p.upper() if len(p) == 1 else p[0].upper() + p[1:]))
    return parts


def combo_users(combo, skip_raw=""):
    """Who else uses this key combination in bind.conf, in plain words."""
    wanted = norm_combo(combo)
    if wanted is None:
        return []

    def canon(text):
        mods, _, key = text.partition(",")
        return frozenset(m.upper() for m in mods.split("+") if m.upper() != "NONE"), key.lower()

    found = []
    try:
        with open(BIND_PATH, encoding="utf-8") as fh:
            lines = fh.read().splitlines()
    except FileNotFoundError:
        return []
    for line in lines:
        if not line.startswith("bind=") or line == skip_raw:
            continue
        fields = line[len("bind="):].split(",")
        if len(fields) > 1 and canon(",".join(fields[:2])) == canon(wanted):
            what = " ".join(fields[2:]).split()
            word = os.path.basename(what[-1]) if what else ""
            found.append(FRIENDLY.get(word, word.replace("_", " ") or "another shortcut"))
    return found


TOOLS = [
    ("mango", "The window manager"),
    ("mmsg", "Talks to the window manager"),
    ("wpctl", "Volume"),
    ("brightnessctl", "Screen brightness"),
    ("playerctl", "Music controls"),
    ("swaync-client", "Notifications"),
    ("cliphist", "Clipboard history"),
    ("wtype", "Types dictated text"),
]

MENUS = [
    ("controlcenter", "Control center"), ("launcher", "Launcher"),
    ("music", "Music"), ("calendar", "Calendar"),
    ("notifications", "Notifications"), ("clipboard", "Clipboard"),
    ("wallpaper", "Wallpapers"), ("themes", "Themes"),
    ("power", "Power"),
]

DAYS = "Monday Tuesday Wednesday Thursday Friday Saturday Sunday".split()
MONTHS = "January February March April May June July August September October November December".split()

# Sliders stop here, where values still make sense; the config may go further.
REACH = {"collapsed_width": 240, "bar_height": 56, "gap_top": 60, "expanded_height": 400,
         "anim_ms": 600, "menu_dwell_sec": 60}

# id, name, motion_energy, anim_ms
FEELS = [("calm", "Calm", 20, 220), ("normal", "Normal", 50, 160), ("lively", "Lively", 80, 180)]

CSS = """
window.dynamite { --sidebar-bg-color: color-mix(in srgb, var(--window-bg-color) 94%, var(--window-fg-color)); --sidebar-backdrop-color: var(--sidebar-bg-color); font-family: "Adwaita Sans", Inter, sans-serif; font-size: 11pt; }
.dynamite .numeric { font-feature-settings: "tnum"; }
.dynamite .scene { border-radius: 16px; background: #14161b; }
.dynamite .scene picture { border-radius: 16px; }
.dynamite .stand-in { background: #000; color: #fff; border-radius: 99px; font-weight: 600; font-size: 10pt; }
.dynamite flowbox { padding: 0; }
.dynamite flowboxchild, .dynamite gridview > child { padding: 0; border-radius: 14px; background: none; outline-offset: 2px; }
.dynamite .tile { border-radius: 14px; background: var(--card-bg-color); color: var(--card-fg-color); box-shadow: inset 0 0 0 1px var(--card-shade-color); transition: box-shadow 160ms ease; }
.dynamite .tile .caption-row { padding: 9px 12px 10px; }
.dynamite flowboxchild:hover .tile, .dynamite gridview > child:hover .tile { box-shadow: 0 0 0 2px alpha(currentColor, .28); }
.dynamite .tile.chosen, .dynamite flowboxchild:hover .tile.chosen, .dynamite gridview > child:hover .tile.chosen { box-shadow: 0 0 0 3px var(--accent-bg-color); }
.dynamite .tile .tick { color: var(--accent-color); opacity: 0; transition: opacity 160ms ease; }
.dynamite .tile.chosen .tick { opacity: 1; }
.dynamite .badge-tick { background: var(--accent-bg-color); color: var(--accent-fg-color); border-radius: 99px; padding: 4px; margin: 8px; opacity: 0; }
.dynamite .tile.chosen .badge-tick { opacity: 1; }
.dynamite .keycap { background: var(--card-bg-color); box-shadow: inset 0 0 0 1px var(--border-color), inset 0 -2px 0 var(--border-color); border-radius: 7px; padding: 3px 8px 5px; font-size: 10pt; font-weight: 600; }
.dynamite row scale { margin: 0; padding-top: 0; padding-bottom: 0; }
.dynamite row .reset { opacity: 0; transition: opacity 140ms ease; }
.dynamite row .reset.useful { opacity: .75; }
.dynamite row.found { background: alpha(var(--accent-bg-color), .28); }
.dynamite row { transition: background 300ms ease; }
.dynamite .state-good { color: var(--success-color); }
.dynamite .state-bad { color: var(--warning-color); }
.dynamite .lock-clock { color: #fff; font-weight: 700; }
.dynamite .lock-date { color: alpha(#fff, .86); font-weight: 500; }
.dynamite .lock-field { background: alpha(#101014, .72); color: alpha(#fff, .8); border-radius: 99px; padding: 8px 24px; }
.dynamite .record-box { border-radius: 14px; background: var(--card-bg-color); padding: 26px 18px; }
"""


class Store:
    """The configuration as the window shows it. Changes save themselves."""

    WAIT_MS = 140

    def __init__(self):
        self.values, _ = load_config()
        self._pending = {}
        self._timer = 0
        self._watchers = []
        os.makedirs(CONFIG_DIR, exist_ok=True)
        self._monitor = Gio.File.new_for_path(CONFIG_DIR).monitor_directory(
            Gio.FileMonitorFlags.WATCH_MOVES, None)
        self._monitor.connect("changed", self._file_changed)
        self._reread = 0

    def watch(self, keys, call, now=True):
        self._watchers.append((tuple(keys), call))
        if now:
            call()

    def _tell(self, changed):
        for keys, call in self._watchers:
            if any(k in changed for k in keys):
                call()

    def set(self, key, value):
        if self.values.get(key) == value:
            return
        self.values[key] = value
        self._pending[key] = value
        if self._timer:
            GLib.source_remove(self._timer)
        self._timer = GLib.timeout_add(self.WAIT_MS, self._save)
        self._tell({key})

    def set_many(self, changes):
        for key, value in changes.items():
            self.set(key, value)

    def _save(self):
        self._timer = 0
        self.flush()
        return GLib.SOURCE_REMOVE

    def flush(self):
        """Save now and have the island read it."""
        if self._timer:
            GLib.source_remove(self._timer)
            self._timer = 0
        if self._pending:
            changes, self._pending = self._pending, {}
            update_config(changes)
            threading.Thread(target=poke_reload, daemon=True).start()

    def _file_changed(self, _mon, file, other, _event):
        if CONFIG_PATH in (file.get_path(), other.get_path() if other else None) and not self._reread:
            self._reread = GLib.timeout_add(80, self._read_again)

    def _read_again(self):
        self._reread = 0
        values, _ = load_config()
        values.update(self._pending)
        changed = {k for k in values if values[k] != self.values.get(k)}
        self.values = values
        if changed:
            self._tell(changed)
        return GLib.SOURCE_REMOVE


class Renderer:
    """Pictures of the island, drawn by the island's own program."""

    def __init__(self):
        self._busy = {}
        self._next = {}

    def ask(self, slot, args, call):
        """Newest question per `slot` wins; call({name: texture})."""
        if slot in self._busy:
            self._next[slot] = (args, call)
            return
        try:
            proc = Gio.Subprocess.new([ISLAND_BIN, "render", *args],
                                      Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_SILENCE)
        except GLib.Error:
            call({})
            return
        self._busy[slot] = proc
        proc.communicate_async(None, None, self._done, (slot, call))

    def _done(self, proc, result, data):
        slot, call = data
        textures = {}
        try:
            _ok, out, _err = proc.communicate_finish(result)
            if proc.get_successful():
                for name, (w, h, px) in parse_pictures(out.get_data()).items():
                    textures[name] = Gdk.MemoryTexture.new(
                        w, h, Gdk.MemoryFormat.B8G8R8A8_PREMULTIPLIED, GLib.Bytes.new(px), w * 4)
        except (GLib.Error, ValueError):
            pass
        del self._busy[slot]
        call(textures)
        if slot in self._next:
            self.ask(slot, *self._next.pop(slot))


class Images:
    """Wallpapers at the size they are shown at, loaded off the main thread."""

    KEEP = 110
    FOLDER = os.path.join(GLib.get_user_cache_dir(), "dynamite-settings")

    def __init__(self):
        self._pool = ThreadPoolExecutor(max_workers=3)
        self._kept = OrderedDict()

    def get(self, path, width, height, call, top=False):
        key = (path, width, height, top, self._stamp(path))
        if key in self._kept:
            self._kept.move_to_end(key)
            call(self._kept[key])
            return
        self._pool.submit(self._load, key, call)

    @staticmethod
    def _stamp(path):
        try:
            return os.stat(path).st_mtime_ns
        except OSError:
            return 0

    @staticmethod
    def rough(name):
        """The small copy the island keeps of a library picture, at once."""
        path = os.path.join(CONFIG_DIR, "library", "thumbs", os.path.splitext(name)[0] + "-225.rgba")
        try:
            with open(path, "rb") as fh:
                px = fh.read()
        except OSError:
            return None
        height = len(px) // (225 * 4)
        if not height or len(px) != 225 * 4 * height:
            return None
        return Gdk.MemoryTexture.new(225, height, Gdk.MemoryFormat.R8G8B8A8, GLib.Bytes.new(px), 225 * 4)

    def _load(self, key, call):
        path, width, height, top, _ = key
        kept = os.path.join(self.FOLDER, hashlib.sha1(repr(key).encode()).hexdigest() + ".jpg")
        try:
            pix = GdkPixbuf.Pixbuf.new_from_file(kept)
        except GLib.Error:
            pix = self._read(path, width, height, top)
            if pix is not None:
                try:
                    os.makedirs(self.FOLDER, exist_ok=True)
                    tmp = f"{kept}.{os.getpid()}"
                    pix.savev(tmp, "jpeg", ["quality"], ["90"])
                    os.replace(tmp, kept)
                except (OSError, GLib.Error):
                    pass
        GLib.idle_add(self._loaded, key, pix, call)

    @staticmethod
    def _read(path, width, height, top):
        try:
            _info, iw, ih = GdkPixbuf.Pixbuf.get_file_info(path)
            if top:  # as wide as the whole screen, then its top middle
                sw, sh = top
                k = max(sw / iw, sh / ih)
            else:
                k = max(width / iw, height / ih)
            w, h = max(width, round(iw * k)), max(height, round(ih * k))
            pix = GdkPixbuf.Pixbuf.new_from_file_at_scale(path, w, h, False)
            y = max(0, (h - top[1]) // 2) if top else (h - height) // 2
            return pix.new_subpixbuf((w - width) // 2, min(y, h - height), width, height).copy()
        except (GLib.Error, TypeError, ZeroDivisionError):
            return None

    def _loaded(self, key, pix, call):
        texture = None
        if pix is not None:
            fmt = Gdk.MemoryFormat.R8G8B8A8 if pix.get_has_alpha() else Gdk.MemoryFormat.R8G8B8
            texture = Gdk.MemoryTexture.new(pix.get_width(), pix.get_height(), fmt,
                                            pix.read_pixel_bytes(), pix.get_rowstride())
            self._kept[key] = texture
            while len(self._kept) > self.KEEP:
                self._kept.popitem(last=False)
        call(texture)
        return GLib.SOURCE_REMOVE


def current_wallpaper(values):
    """The picture behind the island now."""
    shown = os.path.join(HOME, ".config", "mango", "wallpaper", "wallpaper.png")
    chosen = os.path.join(LIB_IMAGES, os.path.basename(values.get("wallpaper") or ""))
    if values.get("wallpaper") and os.path.isfile(chosen):
        return chosen
    return shown if os.path.isfile(shown) else ""


def sized(texture, width, height, lift=0):
    """`texture` at a size in logical px, its first `lift` px cut off the top."""
    snap = Gtk.Snapshot()
    snap.push_clip(Graphene.Rect().init(0, 0, width, height - lift))
    snap.append_texture(texture, Graphene.Rect().init(0, -lift, width, height))
    snap.pop()
    return snap.to_paintable(Graphene.Size().init(width, height - lift))


class TopPicture(Gtk.Widget):
    """A picture as wide as its place, cut off at the bottom."""

    def __init__(self, **props):
        super().__init__(overflow=Gtk.Overflow.HIDDEN, **props)
        self.texture = None

    def show_texture(self, texture):
        self.texture = texture
        self.queue_draw()

    def do_measure(self, _orientation, _size):
        return 0, 0, -1, -1

    def do_snapshot(self, snap):
        if self.texture:
            w = self.get_width()
            snap.append_scaled_texture(self.texture, Gsk.ScalingFilter.TRILINEAR, Graphene.Rect().init(
                0, 0, w, self.texture.get_height() * w / self.texture.get_width()))


def screen_size(widget):
    monitors = widget.get_display().get_monitors()
    if monitors.get_n_items():
        g = monitors.get_item(0).get_geometry()
        return g.width, g.height
    return 1504, 1002


def quiet_scroll(widget):
    """Scrolling the page must not change a value under the pointer."""
    found = widget.observe_controllers()
    for c in [found.get_item(i) for i in range(found.get_n_items())]:
        if isinstance(c, Gtk.EventControllerScroll):
            widget.remove_controller(c)


def keycaps(parts):
    box = Gtk.Box(spacing=5, valign=Gtk.Align.CENTER)
    for part in parts:
        cap = Gtk.Label(label=part)
        cap.add_css_class("keycap")
        box.append(cap)
    return box


# ---------------------------------------------------------------- rows
class SliderRow(Adw.ActionRow):
    def __init__(self, store, key, title, subtitle, unit=""):
        super().__init__(title=title, subtitle=subtitle)
        _, self.default, lo, hi, step = KEYS[key]
        self.store, self.key, self.unit, self._syncing = store, key, unit, False
        self.back = Gtk.Button(icon_name="edit-undo-symbolic", valign=Gtk.Align.CENTER,
                               tooltip_text=f"Back to {self.default}{unit}")
        for c in ("flat", "circular", "reset"):
            self.back.add_css_class(c)
        self.back.connect("clicked", lambda *_: store.set(key, self.default))
        self.scale = Gtk.Scale(adjustment=Gtk.Adjustment(
            lower=lo, upper=REACH.get(key, hi), step_increment=step, page_increment=step * 5),
            valign=Gtk.Align.CENTER, width_request=190, draw_value=False)
        self.scale.update_property([Gtk.AccessibleProperty.LABEL], [title])
        quiet_scroll(self.scale)
        self.most = hi
        self.number = Gtk.Label(xalign=1, width_chars=6)
        self.number.add_css_class("numeric")
        self.number.add_css_class("dim-label")
        for w in (self.back, self.scale, self.number):
            self.add_suffix(w)
        self.scale.connect("value-changed", self._moved)
        store.watch([key], self._sync)

    def _moved(self, scale):
        if not self._syncing:
            step = KEYS[self.key][4]
            self.store.set(self.key, int(round(scale.get_value() / step) * step))

    def _sync(self):
        value = int(self.store.values[self.key])
        if int(round(self.scale.get_value())) != value:
            self._syncing = True
            if value > self.scale.get_adjustment().get_upper():
                self.scale.get_adjustment().set_upper(self.most)
            self.scale.set_value(value)
            self._syncing = False
        self.number.set_label(f"{value}{self.unit}")
        useful = value != self.default
        (self.back.add_css_class if useful else self.back.remove_css_class)("useful")
        self.back.set_sensitive(useful)


def ToggleRow(store, key, title, subtitle=""):  # AdwSwitchRow is final
    row = Adw.SwitchRow(title=title, subtitle=subtitle)
    store.watch([key], lambda: row.set_active(bool(store.values[key])))
    row.connect("notify::active", lambda *_: store.set(key, row.get_active()))
    return row


class ChoiceRow(Adw.ComboRow):
    def __init__(self, store, key, title, subtitle, options):
        super().__init__(title=title, subtitle=subtitle,
                         model=Gtk.StringList.new([text for _, text in options]))
        ids = [value for value, _ in options]

        def sync():
            now = store.values.get(key)
            self.set_selected(ids.index(now) if now in ids else 0)
        store.watch([key], sync)
        self.connect("notify::selected", lambda *_: store.set(key, ids[self.get_selected()]))


class Scene(Gtk.Overlay):
    """The top of the screen, at its real size, with the island on it."""

    def __init__(self, win, height=190):
        super().__init__(overflow=Gtk.Overflow.HIDDEN, height_request=height)
        self.add_css_class("scene")
        self.win, self.h = win, height
        self.wall = Gtk.Picture(content_fit=Gtk.ContentFit.COVER, can_shrink=True, vexpand=True)
        self.set_child(self.wall)
        self.pill = Gtk.Picture(can_shrink=True, halign=Gtk.Align.CENTER, valign=Gtk.Align.START)
        self.add_overlay(self.pill)
        self.stand_in = Gtk.Label(halign=Gtk.Align.CENTER, valign=Gtk.Align.START, visible=False)
        self.stand_in.add_css_class("stand-in")
        self.add_overlay(self.stand_in)
        self.update_property([Gtk.AccessibleProperty.LABEL], ["Preview of the island on your wallpaper"])
        win.store.watch(["wallpaper"], self.draw_wall)
        win.store.watch(["style", "theme", "wallpaper", "bar_height", "collapsed_width",
                         "gap_top", "clock_24h"], self.draw_pill)

    def draw_wall(self):
        path = current_wallpaper(self.win.store.values)
        if path:
            self.win.images.get(path, 1000, self.h, self._wall_ready, top=screen_size(self.win))

    def _wall_ready(self, texture):
        if texture:
            self.wall.set_paintable(texture)

    def draw_pill(self):
        v = self.win.store.values
        self._size = (int(v["collapsed_width"]), int(v["bar_height"]), int(v["gap_top"]))
        self.win.renderer.ask(("pill", id(self)), [
            "--pill", f"{self._size[0]}x{self._size[1]}", "--24h" if v["clock_24h"] else "--12h",
            f"pill:{v['style'] or 'classic'}"], self._pill_ready)

    def _pill_ready(self, textures):
        w, h, gap = self._size
        texture = next(iter(textures.values()), None)
        self.pill.set_visible(texture is not None)
        self.stand_in.set_visible(texture is None)
        if texture is None:  # an older island that cannot draw previews
            self.stand_in.set_label(time.strftime("%H:%M" if self.win.store.values["clock_24h"] else "%I:%M"))
            self.stand_in.set_size_request(w, h)
            self.stand_in.set_margin_top(gap)
            return
        pw, ph = texture.get_width() // 2, texture.get_height() // 2
        # The picture has room for a shadow all round; the gap is the pill's.
        room = (ph - h) // 2
        cut = max(0, room - gap)
        self.pill.set_paintable(sized(texture, pw, ph, cut))
        self.pill.set_margin_top(max(0, gap - room))


class LockScene(Gtk.Overlay):
    """The lock screen, small."""

    HEIGHT = 300

    def __init__(self, win):
        super().__init__(overflow=Gtk.Overflow.HIDDEN, height_request=self.HEIGHT)
        self.add_css_class("scene")
        self.win = win
        self.wall = Gtk.Picture(content_fit=Gtk.ContentFit.COVER, can_shrink=True, vexpand=True)
        self.set_child(self.wall)
        self.shade = Gtk.DrawingArea()
        self.shade.set_draw_func(self._shade)
        self.add_overlay(self.shade)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER, halign=Gtk.Align.CENTER)
        self.clock, self.date = Gtk.Label(), Gtk.Label()
        self.field = Gtk.Label(halign=Gtk.Align.CENTER, margin_top=18, width_request=170)
        for label, name in ((self.clock, "lock-clock"), (self.date, "lock-date"), (self.field, "lock-field")):
            label.add_css_class(name)
            box.append(label)
        self.add_overlay(box)
        win.store.watch(["wallpaper"], self._load)
        win.store.watch(["lock_dim", "lock_clock_size", "lock_show_date", "lock_show_hint", "clock_24h"], self.sync)

    def _load(self):
        path = current_wallpaper(self.win.store.values)
        if path:
            self.win.images.get(path, 960, 640, lambda t: t and self.wall.set_paintable(t))

    def _shade(self, _area, cr, _w, _h):
        cr.set_source_rgba(0, 0, 0, self.win.store.values["lock_dim"] / 100)
        cr.paint()

    def sync(self):
        v, now = self.win.store.values, GLib.DateTime.new_now_local()
        px = round(v["lock_clock_size"] * self.HEIGHT / 1002)
        size = Pango.AttrList()
        size.insert(Pango.attr_size_new_absolute(px * Pango.SCALE))
        self.clock.set_attributes(size)
        self.clock.set_label(now.format("%H:%M" if v["clock_24h"] else "%I:%M"))
        # In English, as the island writes it, whatever the system speaks.
        self.date.set_label(f"{DAYS[now.get_day_of_week() - 1]}, {now.get_day_of_month()} {MONTHS[now.get_month() - 1]}")
        self.date.set_visible(bool(v["lock_show_date"]))
        self.field.set_label("Unlock Surface" if v["lock_show_hint"] else " ")
        self.shade.queue_draw()


# ---------------------------------------------------------------- shortcut dialog
class ShortcutDialog(Adw.Dialog):
    def __init__(self, win, row, save, remove):
        super().__init__(title="Edit shortcut" if row else "New shortcut", content_width=440)
        self.win, self._save, self.raw = win, save, row["raw"] if row else ""
        self.combo = self.before = row["combo"] if row else ""
        cmd = row["cmd"] if row else ACTION_CMD["launcher"]
        known = next((i for i, (w, _) in enumerate(ACTIONS)
                      if cmd == ACTION_CMD[w] or cmd.endswith("/dynamite-rust " + w)), len(ACTIONS))

        bar = Adw.HeaderBar(show_end_title_buttons=False, show_start_title_buttons=False)
        cancel = Gtk.Button(label="Cancel")
        cancel.connect("clicked", lambda *_: self.close())
        self.ok = Gtk.Button(label="Save")
        self.ok.add_css_class("suggested-action")
        self.ok.connect("clicked", self._finish)
        bar.pack_start(cancel)
        bar.pack_end(self.ok)

        self.box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12, focusable=True)
        self.box.add_css_class("record-box")
        self.caps = Adw.Bin(halign=Gtk.Align.CENTER, height_request=32)
        self.say = Gtk.Label(wrap=True, justify=Gtk.Justification.CENTER)
        self.say.add_css_class("dim-label")
        self.record = Gtk.ToggleButton(label="Record keys", halign=Gtk.Align.CENTER)
        self.record.add_css_class("pill")
        self.record.connect("toggled", self._recording)
        for w in (self.caps, self.say, self.record):
            self.box.append(w)

        group = Adw.PreferencesGroup()
        self.action = Adw.ComboRow(title="Opens", model=Gtk.StringList.new(
            [label for _, label in ACTIONS] + ["Custom command"]))
        self.action.set_selected(known)
        self.command = Adw.EntryRow(title="Command", text=cmd if known == len(ACTIONS) else "")
        self.typed = Adw.EntryRow(title="Keys, typed out", text=self.combo.replace("+", " + "))
        self.typed.connect("changed", self._typed)
        self.command.connect("changed", lambda *_: self._check())
        self.action.connect("notify::selected", lambda *_: self._check())
        for w in (self.action, self.command, self.typed):
            group.add(w)

        page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=18, margin_top=6,
                       margin_bottom=24, margin_start=18, margin_end=18)
        page.append(self.box)
        page.append(group)
        if row:
            gone = Gtk.Button(label="Remove shortcut", halign=Gtk.Align.CENTER)
            gone.add_css_class("destructive-action")
            gone.add_css_class("pill")
            gone.connect("clicked", lambda *_: (self.close(), remove()))
            page.append(gone)
        view = Adw.ToolbarView(content=page)
        view.add_top_bar(bar)
        self.set_child(view)

        keys = Gtk.EventControllerKey(propagation_phase=Gtk.PropagationPhase.CAPTURE)
        keys.connect("key-pressed", self._pressed)
        self.add_controller(keys)
        self.connect("closed", lambda *_: self._hold(False))
        self._check()

    def _hold(self, on):
        """Ask the window manager to leave Super and friends to this dialog."""
        top = self.win.get_surface()
        if isinstance(top, Gdk.Toplevel):
            top.inhibit_system_shortcuts(None) if on else top.restore_system_shortcuts()

    def _recording(self, button):
        on = button.get_active()
        self._hold(on)
        button.set_label("Listening…" if on else "Record keys")
        if on:
            self.box.grab_focus()
        self._check()

    def _pressed(self, _ctl, keyval, _code, state):
        if not self.record.get_active():
            return False
        name = Gdk.keyval_name(Gdk.keyval_to_lower(keyval)) or ""
        if name.split("_")[0] in ("Super", "Control", "Alt", "Shift", "Meta", "Hyper", "ISO") or not name:
            return True
        if name == "Escape" and not state & (Gdk.ModifierType.SUPER_MASK | Gdk.ModifierType.CONTROL_MASK
                                            | Gdk.ModifierType.ALT_MASK):
            self.record.set_active(False)
            return True
        mods = [m for m, mask in (("SUPER", Gdk.ModifierType.SUPER_MASK), ("CTRL", Gdk.ModifierType.CONTROL_MASK),
                                  ("ALT", Gdk.ModifierType.ALT_MASK), ("SHIFT", Gdk.ModifierType.SHIFT_MASK)) if state & mask]
        self.typed.set_text(" + ".join(mods + [name]))
        self.record.set_active(False)
        return True

    def _typed(self, entry):
        self.combo = entry.get_text().replace(" ", "")
        self._check()

    def _command(self):
        i = self.action.get_selected()
        return ACTION_CMD[ACTIONS[i][0]] if i < len(ACTIONS) else self.command.get_text().strip()

    def _check(self):
        own = self.action.get_selected() == len(ACTIONS)
        self.command.set_visible(own)
        self.caps.set_child(keycaps(combo_parts(self.combo)) if self.combo else None)
        valid = norm_combo(self.combo) is not None
        taken = combo_users(self.combo, self.raw) if valid else []
        if self.record.get_active():
            text = "Press the keys you want. Esc stops."
        elif taken:
            text = f"Already used for {taken[0].lower()}."
        elif valid and "+" not in self.combo:
            text = "Without Super, Ctrl or Alt this key stops working everywhere else."
        elif valid:
            text = "" if self.combo.lower() == self.before.lower() else "This combination is free."
        else:
            text = "No keys yet."
        self.say.set_label(text)
        self.ok.set_sensitive(valid and not taken and bool(self._command()))

    def _finish(self, *_):
        row = {"combo": self.combo, "cmd": self._command(), "raw": self.raw}
        self.close()
        self._save(row)


# ---------------------------------------------------------------- window
class SettingsWindow(Adw.ApplicationWindow):
    PAGES = [
        ("appearance", "preferences-desktop-appearance-symbolic", "Appearance"),
        ("island", "preferences-desktop-display-symbolic", "Island"),
        ("motion", "preferences-desktop-apps-symbolic", "Motion and menus"),
        ("lock", "system-lock-screen-symbolic", "Lock screen"),
        None,
        ("keys", "input-keyboard-symbolic", "Shortcuts"),
        ("dictation", "audio-input-microphone-symbolic", "Dictation"),
        ("system", "preferences-system-symbolic", "System"),
    ]
    OLD_NAMES = {"home": "appearance", "about": "system", "power": "system"}

    def __init__(self, app, page="appearance"):
        super().__init__(application=app, title="Dynamite Settings",
                         default_width=1000, default_height=740,
                         width_request=360, height_request=420)
        self.add_css_class("dynamite")
        provider = Gtk.CssProvider()
        provider.load_from_string(CSS)
        Gtk.StyleContext.add_provider_for_display(
            self.get_display(), provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        self._follow_colours()

        self.store, self.renderer, self.images = Store(), Renderer(), Images()
        self._pages, self._finds = {}, []
        self._tiles = {}
        self._building = ""

        self.nav = Adw.NavigationView()
        self.split = Adw.NavigationSplitView(
            sidebar=self._sidebar(), min_sidebar_width=210, max_sidebar_width=250,
            content=Adw.NavigationPage(child=self.nav, title="Settings"))
        self.toasts = Adw.ToastOverlay(child=self.split)
        self.set_content(self.toasts)
        narrow = Adw.Breakpoint.new(Adw.BreakpointCondition.parse("max-width: 720sp"))
        narrow.add_setter(self.split, "collapsed", True)
        self.add_breakpoint(narrow)
        self._phone = Adw.Breakpoint.new(Adw.BreakpointCondition.parse("max-width: 500sp"))
        self._phone.add_setter(self.split, "collapsed", True)
        self.add_breakpoint(self._phone)

        for name, call in (("reset", self._ask_reset), ("about", self._about), ("find", self._start_search),
                           ("folder", lambda *_: self._open_uri(CONFIG_DIR))):
            action = Gio.SimpleAction.new(name, None)
            action.connect("activate", call)
            self.add_action(action)
        app.set_accels_for_action("win.find", ["<Control>f"])
        app.set_accels_for_action("window.close", ["<Control>w", "<Control>q"])

        Adw.StyleManager.get_default().set_color_scheme(Adw.ColorScheme.PREFER_DARK)
        page = self.OLD_NAMES.get(page, page)
        self.show_page(page if page in self._rows else "appearance")
        self.set_focus(self.list.get_selected_row())
        # The other pages are built once the window is up, for the search.
        GLib.timeout_add(250, self._build_next)
        self._tick = GLib.timeout_add_seconds(1, self._every_second)
        self._minute = time.localtime().tm_min
        self.connect("close-request", self._closing)

    # ---------- window furniture
    def _follow_colours(self):
        """The island writes the wallpaper's colours to gtk.css. GTK reads
        that only at start, so follow later changes here."""
        path = os.path.join(XDG_CONFIG, "gtk-4.0", "gtk.css")
        self._colours = Gtk.CssProvider()
        self._colours_file = Gio.File.new_for_path(path)
        self._colours_monitor = self._colours_file.monitor_file(Gio.FileMonitorFlags.WATCH_MOVES, None)
        added = []

        def changed(*_):
            if not os.path.isfile(path):
                return
            self._colours.load_from_path(path)
            if not added:
                added.append(True)
                Gtk.StyleContext.add_provider_for_display(
                    self.get_display(), self._colours, Gtk.STYLE_PROVIDER_PRIORITY_USER + 1)
        self._colours_monitor.connect("changed", changed)

    def _sidebar(self):
        menu = Gio.Menu()
        menu.append("Reset settings…", "win.reset")
        menu.append("Open settings folder", "win.folder")
        menu.append("About Dynamite", "win.about")
        bar = Adw.HeaderBar(title_widget=Adw.WindowTitle(title="Dynamite"))
        bar.pack_end(Gtk.MenuButton(icon_name="open-menu-symbolic", menu_model=menu, primary=True,
                                    tooltip_text="Main menu"))
        self.search = Gtk.SearchEntry(placeholder_text="Search settings", margin_start=12,
                                      margin_end=12, margin_bottom=6, margin_top=2)
        self.search.connect("search-changed", self._searched)
        self.search.connect("activate", lambda *_: self._open_first_result())
        self.search.connect("stop-search", lambda *_: self.search.set_text(""))

        self.list = Gtk.ListBox(selection_mode=Gtk.SelectionMode.SINGLE)
        self.list.add_css_class("navigation-sidebar")
        self._rows, self._section_after = {}, set()
        for item in self.PAGES:
            if item is None:
                self._section_after.add(len(self._rows))
                continue
            name, icon, title = item
            box = Gtk.Box(spacing=12, margin_top=3, margin_bottom=3)
            box.append(Gtk.Image(icon_name=icon))
            box.append(Gtk.Label(label=title, xalign=0, ellipsize=Pango.EllipsizeMode.END))
            row = Gtk.ListBoxRow(child=box)
            row.page_name = name
            self._rows[name] = row
            self.list.append(row)
        self.list.set_header_func(lambda row, before, *_: row.set_header(
            Gtk.Separator(margin_top=6, margin_bottom=6) if row.get_index() in self._section_after else None))
        self.list.connect("row-activated", lambda _l, row: self.show_page(row.page_name))

        self.results = Gtk.ListBox(selection_mode=Gtk.SelectionMode.NONE)
        self.results.add_css_class("navigation-sidebar")
        self.results.connect("row-activated", lambda _l, row: self._go_to(row.target))
        self.nothing = Adw.StatusPage(title="Nothing found", description="Try another word.",
                                      icon_name="system-search-symbolic")
        self.nothing.add_css_class("compact")
        self.side = Gtk.Stack(transition_type=Gtk.StackTransitionType.CROSSFADE, transition_duration=120, vexpand=True)
        for name, child in (("pages", self.list), ("results", self.results), ("nothing", self.nothing)):
            self.side.add_named(Gtk.ScrolledWindow(child=child, hscrollbar_policy=Gtk.PolicyType.NEVER), name)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        box.append(self.search)
        box.append(self.side)
        view = Adw.ToolbarView(content=box)
        view.add_top_bar(bar)
        return Adw.NavigationPage(child=view, title="Dynamite")

    def toast(self, text, button="", call=None):
        toast = Adw.Toast(title=GLib.markup_escape_text(text), timeout=4)
        if button:
            toast.set_button_label(button)
            toast.connect("button-clicked", lambda *_: call())
        self.toasts.add_toast(toast)

    # ---------- pages
    def _page(self, name):
        if name not in self._pages:
            title = next(p[2] for p in self.PAGES if p and p[0] == name)
            self._building = name
            page = Adw.PreferencesPage()
            getattr(self, f"_build_{name}")(page)
            view = Adw.ToolbarView(content=page)
            view.add_top_bar(Adw.HeaderBar())
            self._pages[name] = Adw.NavigationPage(child=view, title=title, tag=name)
        return self._pages[name]

    def _build_next(self):
        for name in self._rows:
            if name not in self._pages:
                self._page(name)
                return GLib.SOURCE_CONTINUE
        return GLib.SOURCE_REMOVE

    def show_page(self, name):
        page = self._page(name)
        if self.visible_page() != name or self.nav.get_visible_page() is not page:
            self.nav.replace([page])
        self.list.select_row(self._rows[name])
        self.split.set_show_content(True)
        self._refresh(name)

    def visible_page(self):
        stack = self.nav.get_navigation_stack()
        return stack.get_item(0).get_tag() if stack.get_n_items() else None

    def _group(self, page, title="", description="", suffix=None):
        group = Adw.PreferencesGroup(title=title, description=description)
        if suffix:
            group.set_header_suffix(suffix)
        page.add(group)
        return group

    def _add(self, group, row, words=""):
        """Add a row and let the search find it."""
        group.add(row)
        if isinstance(row, SliderRow):
            self._phone.add_setter(row.scale, "width-request", 120)
            self._phone.add_setter(row.back, "visible", False)
        self._finds.append((row.get_title(), words, self._building, row))
        return row

    # ---------- Appearance
    def _build_appearance(self, page):
        top = self._group(page)
        top.add(Scene(self))
        wall = Adw.ActionRow(title="Wallpaper", activatable=True)
        wall.add_suffix(Gtk.Image(icon_name="go-next-symbolic"))
        wall.connect("activated", lambda *_: self._open_wallpapers())
        names = {f: name for _id, name, _c, files in load_themes() for f in files}
        self.store.watch(["wallpaper"], lambda: wall.set_subtitle(
            names.get(self.store.values["wallpaper"], "Choose from your library")))
        # A little air between the preview and the row under it.
        below = self._group(page)
        self._add(below, wall, "background picture image anime")

        styles = self._group(page, "Style", "How the island and its menus are drawn.")
        flow = self._flow(1, 2)
        self._style_pictures = {}
        for ident, name in STYLES:
            ident = ident or "classic"
            scene = Gtk.Overlay(height_request=132, overflow=Gtk.Overflow.HIDDEN)
            back = TopPicture()
            menu = TopPicture(margin_top=14, margin_start=26, margin_end=26)
            scene.set_child(back)
            scene.add_overlay(menu)
            self._style_pictures[ident] = (back, menu)
            self._tile(flow, "style", ident, name, scene)
        styles.add(flow)
        flow.connect("child-activated", lambda _f, c: self._choose_style(c.ident))
        self._finds.append(("Style", "classic solid pixel paper manga orbit look", self._building, flow))
        self.store.watch(["style"], lambda: self._mark("style", self.store.values["style"] or "classic"))
        self.store.watch(["theme", "wallpaper", "clock_24h"], self._draw_styles)

        colours = self._group(page, "Colours", "Automatic follows the wallpaper.")
        flow = self._flow(2, 3)
        self._auto_strip = TopPicture(height_request=46)
        self._tile(flow, "theme", "auto", "Automatic", self._auto_strip)
        self._tile(flow, "theme", "obsidian", "Solid black", self._strip(["#000000"]))
        for ident, name, palette, _files in load_themes():
            self._tile(flow, "theme", ident, name, self._strip(palette))
        colours.add(flow)
        flow.connect("child-activated", lambda _f, c: self._choose_theme(c.ident))
        self._finds.append(("Colours", "theme palette accent wallpaper", self._building, flow))
        self.store.watch(["theme"], lambda: self._mark("theme", self.store.values["theme"] or "auto"))
        self.store.watch(["wallpaper"], self._auto_colours)

    def _flow(self, least, most):
        return Gtk.FlowBox(homogeneous=True, min_children_per_line=least, max_children_per_line=most,
                           column_spacing=12, row_spacing=12, selection_mode=Gtk.SelectionMode.NONE,
                           activate_on_single_click=True)

    def _tile(self, flow, kind, ident, name, picture):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, overflow=Gtk.Overflow.HIDDEN, width_request=150)
        box.add_css_class("tile")
        box.append(picture)
        foot = Gtk.Box(spacing=6)
        foot.add_css_class("caption-row")
        foot.append(Gtk.Label(label=name, xalign=0, hexpand=True, ellipsize=Pango.EllipsizeMode.END))
        tick = Gtk.Image(icon_name="object-select-symbolic")
        tick.add_css_class("tick")
        foot.append(tick)
        box.append(foot)
        child = Gtk.FlowBoxChild(child=box)
        child.ident = ident
        child.update_property([Gtk.AccessibleProperty.LABEL], [name])
        flow.append(child)
        self._tiles.setdefault(kind, {})[ident] = (box, child)

    def _mark(self, kind, chosen):
        for ident, (box, child) in self._tiles.get(kind, {}).items():
            on = ident == chosen
            (box.add_css_class if on else box.remove_css_class)("chosen")
            child.update_state([Gtk.AccessibleState.SELECTED], [on])

    def _strip(self, colours):
        area = Gtk.DrawingArea(content_height=46)
        area.colours = colours

        def draw(a, cr, w, h):
            n = max(1, len(a.colours))
            for i, c in enumerate(a.colours):
                rgba = Gdk.RGBA()
                rgba.parse(c)
                cr.set_source_rgb(rgba.red, rgba.green, rgba.blue)
                cr.rectangle(round(i * w / n), 0, round((i + 1) * w / n) - round(i * w / n), h)
                cr.fill()
        area.set_draw_func(draw)
        return area

    def _auto_colours(self):
        path = current_wallpaper(self.store.values)
        if path:
            self.images.get(path, 420, 110, lambda t: t and self._auto_strip.show_texture(t))

    def _draw_styles(self):
        path = current_wallpaper(self.store.values)
        if path:
            self.images.get(path, 420, 264, lambda t: t and [b.show_texture(t) for b, _ in self._style_pictures.values()])
        self.renderer.ask("styles", ["--24h" if self.store.values["clock_24h"] else "--12h",
                                     *(f"menu:{i}" for i in self._style_pictures)], self._styles_ready)

    def _styles_ready(self, textures):
        for name, texture in textures.items():
            self._style_pictures[name.partition(":")[2]][1].show_texture(texture)

    def _on_island(self, key, value, *words):
        """Change a look through the island, which animates it, or in the
        file when it is not running."""
        self.store.flush()
        self.store.values[key] = value
        self.store._tell({key})

        def work():
            if not island_command(*words):
                GLib.idle_add(lambda: update_config({key: value}) and False)
        threading.Thread(target=work, daemon=True).start()

    def _choose_style(self, ident):
        self._on_island("style", "" if ident == "classic" else ident, "style", ident)

    def _choose_theme(self, ident):
        self._on_island("theme", ident, "theme", ident)

    def _choose_wallpaper(self, name, undo=True):
        before = self.store.values["wallpaper"]
        if name == before:
            return
        if not island_running():
            self.toast("Start the island to change the wallpaper.")
            return
        self._on_island("wallpaper", name, "wallpaper", name)
        if undo and before:
            self.toast("Wallpaper changed", "Undo", lambda: self._choose_wallpaper(before, undo=False))

    def _open_wallpapers(self):
        themes = load_themes()
        files = [f for _i, _n, _c, names in themes for f in names if os.path.isfile(os.path.join(LIB_IMAGES, f))]
        bar = Adw.HeaderBar()
        if not files:
            view = Adw.ToolbarView(content=Adw.StatusPage(
                icon_name="image-missing-symbolic", title="No wallpapers yet",
                description="Pictures in the island's library appear here."))
            view.add_top_bar(bar)
            self.nav.push(Adw.NavigationPage(child=view, title="Wallpapers"))
            return
        owner = {f: name for _i, name, _c, names in themes for f in names}
        shown = Gtk.StringList.new(files)
        factory = Gtk.SignalListItemFactory()
        live = {}

        def setup(_f, item):
            pic = Gtk.Picture(content_fit=Gtk.ContentFit.COVER, can_shrink=True, height_request=128, width_request=180)
            tick = Gtk.Image(icon_name="object-select-symbolic", halign=Gtk.Align.END, valign=Gtk.Align.END)
            tick.add_css_class("badge-tick")
            tile = Gtk.Overlay(child=pic, overflow=Gtk.Overflow.HIDDEN, margin_top=6, margin_bottom=6,
                               margin_start=6, margin_end=6)
            tile.add_css_class("tile")
            tile.add_overlay(tick)
            tile.pic = pic
            item.set_child(tile)

        def bind(_f, item):
            name, tile = item.get_item().get_string(), item.get_child()
            tile.name = name
            live[tile] = name
            tile.pic.set_paintable(Images.rough(name))
            tile.update_property([Gtk.AccessibleProperty.LABEL], [owner.get(name, "Wallpaper")])
            (tile.add_css_class if name == self.store.values["wallpaper"] else tile.remove_css_class)("chosen")
            self.images.get(os.path.join(LIB_IMAGES, name), 360, 240,
                            lambda t: t and live.get(tile) == name and tile.pic.set_paintable(t))

        factory.connect("setup", setup)
        factory.connect("bind", bind)
        factory.connect("unbind", lambda _f, item: live.pop(item.get_child(), None))
        grid = Gtk.GridView(model=Gtk.NoSelection(model=shown), factory=factory, min_columns=2, max_columns=5,
                            single_click_activate=True, margin_start=12, margin_end=12, margin_bottom=12)
        grid.connect("activate", lambda _g, i: self._choose_wallpaper(shown.get_string(i)))

        def mark():
            for tile, name in live.items():
                (tile.add_css_class if name == self.store.values["wallpaper"] else tile.remove_css_class)("chosen")
        watcher = (("wallpaper",), mark)
        self.store._watchers.append(watcher)

        pick = Gtk.DropDown.new_from_strings(["All wallpapers"] + [n for _i, n, _c, _f in themes])
        pick.update_property([Gtk.AccessibleProperty.LABEL], ["Collection"])

        def filtered(*_):
            i = pick.get_selected()
            wanted = files if i == 0 else [f for f in themes[i - 1][3] if f in owner]
            shown.splice(0, shown.get_n_items(), wanted)
        pick.connect("notify::selected", filtered)
        bar.pack_end(pick)
        view = Adw.ToolbarView(content=Gtk.ScrolledWindow(child=grid, hscrollbar_policy=Gtk.PolicyType.NEVER))
        view.add_top_bar(bar)
        sub = Adw.NavigationPage(child=view, title="Wallpapers")
        sub.connect("hidden", lambda *_: watcher in self.store._watchers and self.store._watchers.remove(watcher))
        self.nav.push(sub)

    # ---------- Island
    def _build_island(self, page):
        self._group(page).add(Scene(self, 150))
        g = self._group(page, "Pill", "The island when it is closed.")
        self._add(g, SliderRow(self.store, "collapsed_width", "Width", "", " px"), "size pill")
        self._add(g, SliderRow(self.store, "bar_height", "Height", "", " px"), "size thickness pill")
        self._add(g, SliderRow(self.store, "gap_top", "Distance from the top", "", " px"), "gap margin edge")
        g = self._group(page, "Classic style")
        self._add(g, SliderRow(self.store, "expanded_height", "Music menu height", "", " px"), "panel size tall")
        g = self._group(page, "Clock")
        self._add(g, ToggleRow(self.store, "clock_24h", "24-hour clock", "Also on the lock screen"), "time format am pm")

    # ---------- Motion
    def _build_motion(self, page):
        attempt = Gtk.Button(label="Try it", valign=Gtk.Align.CENTER)
        attempt.connect("clicked", self._try_motion)
        g = self._group(page, "Feel", "How the island moves.", attempt)
        toggles = Adw.ToggleGroup(homogeneous=True, valign=Gtk.Align.CENTER, can_shrink=True)
        toggles.add_css_class("round")
        for name, label, _e, _ms in FEELS:
            toggles.add(Adw.Toggle(name=name, label=label))
        row = Adw.ActionRow(title="Character")
        row.add_suffix(toggles)
        self._add(g, row, "calm lively balanced bounce spring")

        def sync():
            now = (self.store.values["motion_energy"], self.store.values["anim_ms"])
            name = next((n for n, _l, e, ms in FEELS if (e, ms) == now), None)
            toggles.set_active_name(name)
            row.set_subtitle("" if name else "Your own mix")
        self.store.watch(["motion_energy", "anim_ms"], sync)

        def chosen(*_):
            feel = next((f for f in FEELS if f[0] == toggles.get_active_name()), None)
            if feel:
                self.store.set_many({"motion_energy": feel[2], "anim_ms": feel[3]})
        toggles.connect("notify::active-name", chosen)
        self._add(g, SliderRow(self.store, "motion_energy", "Bounce", "Low is calm, high is springy", " %"), "energy spring")
        self._add(g, SliderRow(self.store, "anim_ms", "Duration", "0 turns animations off", " ms"), "speed time animation")

        g = self._group(page, "Opening menus")
        hover = self._add(g, ToggleRow(self.store, "hover_open", "Open when the pointer is over the island"), "mouse touch hover")
        target = self._add(g, ChoiceRow(self.store, "hover_state", "Menu that opens", "", HOVER_STATES), "hover default menu")
        hover.bind_property("active", target, "sensitive", GObject.BindingFlags.SYNC_CREATE)
        self._add(g, ToggleRow(self.store, "scroll_cycle", "Scroll to change menus", "Mouse wheel or two fingers on the island"), "wheel cycle")
        self._add(g, SliderRow(self.store, "menu_dwell_sec", "Close by itself after", "0 keeps menus open", " s"), "timeout auto close dwell")

    def _try_motion(self, *_):
        if not island_running():
            self.toast("The island is not running.")
            return
        self.store.flush()

        def work():
            time.sleep(0.15)
            island_command("controlcenter")
            time.sleep(1.5)
            island_command("collapsed")
        threading.Thread(target=work, daemon=True).start()

    # ---------- Lock screen
    def _build_lock(self, page):
        self._lock_scene = LockScene(self)
        self._group(page).add(self._lock_scene)
        g = self._group(page, "Look")
        self._add(g, SliderRow(self.store, "lock_dim", "Darken wallpaper", "", " %"), "dim brightness")
        self._add(g, SliderRow(self.store, "lock_clock_size", "Clock size", ""), "time big")
        self._add(g, ToggleRow(self.store, "lock_show_date", "Show date"), "day")
        self._add(g, ToggleRow(self.store, "lock_show_hint", "Show hint in the password field"), "prompt unlock")
        g = self._group(page, "Try it")
        row = Adw.ActionRow(title="Preview", subtitle="Shows it for 6 seconds without locking")
        b = Gtk.Button(label="Preview", valign=Gtk.Align.CENTER)
        b.connect("clicked", lambda *_: self._lock_command("lock-preview"))
        row.add_suffix(b)
        self._add(g, row, "test lock")
        row = Adw.ActionRow(title="Lock now", subtitle="Your face or password opens it again")
        b = Gtk.Button(label="Lock", valign=Gtk.Align.CENTER)
        b.connect("clicked", lambda *_: self._lock_command("lockscreen"))
        row.add_suffix(b)
        self._add(g, row, "secure howdy")

    def _lock_command(self, word):
        if not island_running():
            self.toast("The island is not running.")
            return
        self.store.flush()
        try:
            subprocess.Popen([ISLAND_BIN, word], start_new_session=True, stdin=subprocess.DEVNULL,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        except OSError:
            self.toast("The lock screen did not start.")

    # ---------- Shortcuts
    def _build_keys(self, page):
        add = Gtk.Button(child=Adw.ButtonContent(icon_name="list-add-symbolic", label="Add"), valign=Gtk.Align.CENTER)
        add.add_css_class("flat")
        add.connect("clicked", lambda *_: self._edit_shortcut(None))
        self._keys_group = self._group(page, "Island", "Select one to change it. Super is the Windows key.", add)
        self._keys_rows = []
        self._finds.append(("Shortcuts", "keyboard keys bind hotkey super", "keys", self._keys_group))
        self._fill_shortcuts()
        g = self._group(page, "Desktop")
        row = Adw.ActionRow(title="All shortcuts", subtitle="Everything MangoWM listens to", activatable=True)
        row.add_suffix(Gtk.Image(icon_name="go-next-symbolic"))
        row.connect("activated", self._all_shortcuts)
        self._add(g, row, "list mango keyboard")

    def _fill_shortcuts(self):
        for row in self._keys_rows:
            self._keys_group.remove(row)
        self._shortcuts = parse_dynamite_lines()
        self._keys_rows = []
        for i, item in enumerate(self._shortcuts):
            word = item["cmd"].split()[-1] if item["cmd"].split() else ""
            title = dict(ACTIONS).get(word, FRIENDLY.get(word, item["cmd"]))
            row = Adw.ActionRow(title=GLib.markup_escape_text(title), activatable=True)
            row.add_suffix(keycaps(combo_parts(item["combo"])))
            row.add_suffix(Gtk.Image(icon_name="go-next-symbolic"))
            row.connect("activated", lambda _r, n=i: self._edit_shortcut(n))
            self._keys_group.add(row)
            self._keys_rows.append(row)
        if not self._shortcuts:
            row = Adw.ActionRow(title="No shortcuts yet", subtitle="Add one to open the island from the keyboard.")
            self._keys_group.add(row)
            self._keys_rows.append(row)

    def _edit_shortcut(self, index):
        rows = list(self._shortcuts)

        def save(row):
            if index is None:
                rows.append(row)
            else:
                rows[index] = row
            self._save_shortcuts(rows)

        def remove():
            del rows[index]
            self._save_shortcuts(rows)
        ShortcutDialog(self, None if index is None else rows[index], save, remove).present(self)

    def _save_shortcuts(self, rows):
        before = list(self._shortcuts)
        result = save_shortcuts(rows)
        self._fill_shortcuts()
        if not result.startswith("Saved"):
            dialog = Adw.AlertDialog(heading="Shortcut not saved", body=result)
            dialog.add_response("ok", "OK")
            dialog.present(self)
            return
        self._reload_mango()
        self.toast("Shortcuts saved", "Undo", lambda: (save_shortcuts(before), self._fill_shortcuts(), self._reload_mango()))

    @staticmethod
    def _reload_mango():
        if shutil.which("mmsg"):
            subprocess.Popen(["mmsg", "dispatch", "reload_config"], stdin=subprocess.DEVNULL,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)

    def _all_shortcuts(self, *_):
        page = Adw.PreferencesPage()
        group = Adw.PreferencesGroup(description="Read only. They live in bind.conf.")
        for caps, what in parse_all_shortcuts():
            row = Adw.ActionRow(title=GLib.markup_escape_text(nice_name(what) if what.islower() else what))
            row.add_suffix(keycaps([p.strip() for p in caps.split(" + ")]))
            group.add(row)
        page.add(group)
        view = Adw.ToolbarView(content=page)
        view.add_top_bar(Adw.HeaderBar())
        self.nav.push(Adw.NavigationPage(child=view, title="All shortcuts"))

    # ---------- Dictation
    def _build_dictation(self, page):
        g = self._group(page, "", "Hold Super + D and speak. Let go, and the text is typed where your cursor is.")
        self._dict_row = Adw.ActionRow(title="Dictation")
        self._dict_button = Gtk.Button(valign=Gtk.Align.CENTER)
        self._dict_button.connect("clicked", self._dictation_action)
        self._dict_row.add_suffix(self._dict_button)
        self._add(g, self._dict_row, "voice speech microphone typing service restart")

        link = Gtk.LinkButton(uri="https://aistudio.google.com/api-keys", label="Get a key", valign=Gtk.Align.CENTER)
        g = self._group(page, "Gemini API key", "Turns speech into text. The key stays on this computer.", link)
        self._key_row = Adw.ActionRow(title="Saved key")
        self._key_remove = Gtk.Button(label="Remove", valign=Gtk.Align.CENTER)
        self._key_remove.connect("clicked", self._ask_remove_key)
        self._key_row.add_suffix(self._key_remove)
        self._add(g, self._key_row, "gemini api google")
        self._key_entry = Adw.PasswordEntryRow(title="New key", show_apply_button=True)
        self._key_entry.connect("apply", self._save_key)
        self._add(g, self._key_entry, "gemini api paste")

    def _refresh_dictation(self):
        def work():
            GLib.idle_add(show, dictation_running())

        def show(running):
            self._dict_row.set_subtitle("Ready" if running else "Not running")
            self._dict_button.set_label("Restart" if running else "Start")
            return GLib.SOURCE_REMOVE
        threading.Thread(target=work, daemon=True).start()
        has = bool(read_api_key())
        self._key_row.set_subtitle("Ready to use" if has else "None. Dictation needs one to work.")
        self._key_remove.set_visible(has)

    def _dictation_action(self, _button):
        self._dict_button.set_sensitive(False)
        self._dict_row.set_subtitle("Starting…")

        def work():
            restart_dictation_binary() if dictation_running() else start_dictation_service()
            time.sleep(1.5)
            GLib.idle_add(done)

        def done():
            self._dict_button.set_sensitive(True)
            self._refresh_dictation()
            return GLib.SOURCE_REMOVE
        threading.Thread(target=work, daemon=True).start()

    def _save_key(self, entry):
        key = entry.get_text().strip()
        if not key:
            return
        save_api_key(key)
        entry.set_text("")
        self._dictation_action(None)
        self._refresh_dictation()
        self.toast("Key saved")

    def _ask_remove_key(self, _button):
        dialog = Adw.AlertDialog(heading="Remove the key?",
                                 body="Dictation stops working until you add another one. "
                                      "You can get a new key from Google AI Studio.")
        dialog.add_response("cancel", "Cancel")
        dialog.add_response("remove", "Remove")
        dialog.set_response_appearance("remove", Adw.ResponseAppearance.DESTRUCTIVE)

        def answered(_d, answer):
            if answer == "remove":
                clear_api_key()
                self._dictation_action(None)
                self._refresh_dictation()
        dialog.connect("response", answered)
        dialog.present(self)

    # ---------- Power, at the top of System
    def _refresh_power(self):
        if self._awake_busy:
            return
        status, running = caffeine8_status(), island_running()
        self._awake_syncing = True
        self._awake.set_active(status == "on")
        self._awake_syncing = False
        self._awake.set_sensitive(running and status != "starting")
        self._awake.set_subtitle(
            "The island is not running" if not running else
            {"starting": "Starting…", "unavailable": "The system refused. Try again after logging in on this screen.",
             "on": "On until you log out or the island stops"}.get(
                status, "For this session only. Your sleep settings stay as they are."))

    def _set_awake(self, *_):
        if self._awake_syncing:
            return
        self._awake_busy, on = True, self._awake.get_active()
        self._awake.set_sensitive(False)

        def work():
            set_caffeine8(on)
            GLib.idle_add(done)

        def done():
            self._awake_busy = False
            self._refresh_power()
            return GLib.SOURCE_REMOVE
        threading.Thread(target=work, daemon=True).start()

    # ---------- System
    def _build_system(self, page):
        g = self._group(page, "Power")
        self._awake = Adw.SwitchRow(title="Stay awake with the lid closed")
        self._awake_busy = self._awake_syncing = False
        self._awake.connect("notify::active", self._set_awake)
        self._add(g, self._awake, "caffeine caffeine8 sleep lid battery power")

        g = self._group(page, "Services")
        self._services = {}
        for key, title in (("island", "Dynamite Island"), ("wm", "MangoWM"), ("dictation", "Dictation")):
            row = Adw.ActionRow(title=title)
            icon, label = Gtk.Image(), Gtk.Label()
            row.add_suffix(label)
            row.add_suffix(icon)
            self._services[key] = (icon, label)
            self._add(g, row, "status running health")
        row = Adw.ActionRow(title="Reload the island", subtitle="Reads its settings again")
        b = Gtk.Button(label="Reload", valign=Gtk.Align.CENTER)
        b.connect("clicked", lambda *_: self.toast(
            "Island reloaded" if island_command("reload") else "The island is not running."))
        row.add_suffix(b)
        self._add(g, row, "restart refresh")

        g = self._group(page, "Open a menu", "See it on the island right away.")
        flow = self._flow(3, 3)
        for word, label in MENUS:
            b = Gtk.Button(label=label, height_request=42)
            b.connect("clicked", lambda _b, w=word: self._open_menu(w))
            child = Gtk.FlowBoxChild(child=b, focusable=False)
            flow.append(child)
        g.add(flow)
        self._finds.append(("Open a menu", " ".join(l for _w, l in MENUS), self._building, flow))

        g = self._group(page, "More")
        row = Adw.ActionRow(title="Displays", subtitle="Scale and resolution", activatable=True)
        row.add_suffix(Gtk.Image(icon_name="go-next-symbolic"))
        row.connect("activated", lambda *_: self._open_menu("displays"))
        self._add(g, row, "screen monitor scaler resolution")
        missing = [name for name, _ in TOOLS if shutil.which(name) is None]
        tools = Adw.ExpanderRow(title="Installed tools", subtitle=(
            "Everything is here" if not missing else "Missing: " + ", ".join(missing)))
        for name, what in TOOLS:
            row = Adw.ActionRow(title=what, subtitle=name)
            icon = Gtk.Image(icon_name="object-select-symbolic" if name not in missing else "dialog-warning-symbolic")
            icon.add_css_class("state-good" if name not in missing else "state-bad")
            icon.update_property([Gtk.AccessibleProperty.LABEL], ["Missing" if name in missing else "Installed"])
            row.add_suffix(icon)
            tools.add_row(row)
        self._add(g, tools, "dependencies programs mmsg wpctl cliphist")

    def _open_menu(self, word):
        if word == "displays":
            try:
                subprocess.Popen([os.path.join(HOME, ".local", "bin", "scaler")], start_new_session=True)
            except OSError:
                self.toast("The display settings are not installed.")
        else:
            def work():
                if not island_command(word):
                    GLib.idle_add(lambda: self.toast("The island is not running.") and False)
            threading.Thread(target=work, daemon=True).start()

    def _refresh_system(self):
        self._refresh_power()

        def work():
            wm = subprocess.run(["pgrep", "-x", "mango"], capture_output=True).returncode == 0
            GLib.idle_add(show, {"island": island_running(), "wm": wm, "dictation": dictation_running()})

        def show(states):
            for key, (icon, label) in self._services.items():
                on = states[key]
                label.set_label("Running" if on else "Stopped")
                icon.set_from_icon_name("object-select-symbolic" if on else "dialog-warning-symbolic")
                for w in (icon, label):
                    w.remove_css_class("state-good")
                    w.remove_css_class("state-bad")
                    w.add_css_class("state-good" if on else "state-bad")
            return GLib.SOURCE_REMOVE
        threading.Thread(target=work, daemon=True).start()

    # ---------- keeping up
    def _refresh(self, name):
        call = getattr(self, f"_refresh_{name}", None)
        if call:
            call()

    def _every_second(self):
        name = self.visible_page()
        if name == "system":
            self._refresh_power()
        minute = time.localtime().tm_min
        if minute != self._minute:
            self._minute = minute
            self.store._tell({"clock_24h"})
        return GLib.SOURCE_CONTINUE

    def _closing(self, *_):
        self.store.flush()
        GLib.source_remove(self._tick)
        return False

    # ---------- search
    def _start_search(self, *_):
        self.split.set_show_content(False)
        self.search.grab_focus()

    def _searched(self, entry):
        words = entry.get_text().lower().split()
        if not words:
            self.side.set_visible_child_name("pages")
            return
        while self._build_next() == GLib.SOURCE_CONTINUE:
            pass
        self.results.remove_all()
        titles = {p[0]: p[2] for p in self.PAGES if p}
        hits = []
        for title, extra, page, widget in self._finds:
            hay = f"{title} {extra} {titles[page]}".lower()
            if all(w in hay for w in words):
                hits.append((not title.lower().startswith(words[0]), words[0] not in title.lower(), title, page, widget))
        hits.sort(key=lambda h: h[:2])
        for _a, _b, title, page, widget in hits:
            box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, margin_top=4, margin_bottom=4)
            box.append(Gtk.Label(label=title, xalign=0, ellipsize=Pango.EllipsizeMode.END))
            where = Gtk.Label(label=titles[page], xalign=0)
            where.add_css_class("dim-label")
            where.add_css_class("caption")
            box.append(where)
            row = Gtk.ListBoxRow(child=box)
            row.target = (page, widget)
            self.results.append(row)
        self.side.set_visible_child_name("results" if hits else "nothing")

    def _open_first_result(self):
        row = self.results.get_row_at_index(0)
        if row and self.side.get_visible_child_name() == "results":
            self._go_to(row.target)

    def _go_to(self, target):
        page, widget = target
        self.show_page(page)

        def point():
            (widget.grab_focus if widget.get_focusable() else lambda: widget.child_focus(Gtk.DirectionType.TAB_FORWARD))()
            if isinstance(widget, Gtk.ListBoxRow):
                widget.add_css_class("found")
                GLib.timeout_add(1100, lambda: widget.remove_css_class("found"))
            return GLib.SOURCE_REMOVE
        GLib.timeout_add(120, point)

    # ---------- menu
    def _ask_reset(self, *_):
        dialog = Adw.AlertDialog(heading="Reset settings?",
                                 body="Size, motion, clock and lock screen go back to how they came. Your style, "
                                      "colours, wallpaper, shortcuts and API key stay.")
        dialog.add_response("cancel", "Cancel")
        dialog.add_response("reset", "Reset")
        dialog.set_response_appearance("reset", Adw.ResponseAppearance.DESTRUCTIVE)

        def answered(_d, answer):
            if answer == "reset":
                keys = [*KEY_ORDER, "hover_state"]
                before = {k: self.store.values[k] for k in keys}
                self.store.set_many({k: DEFAULTS[k] for k in keys})
                self.toast("Settings reset", "Undo", lambda: self.store.set_many(before))
        dialog.connect("response", answered)
        dialog.present(self)

    def _about(self, *_):
        Adw.AboutDialog(application_name="Dynamite", application_icon="preferences-system",
                        version=APP_VERSION, developer_name="xBeurre",
                        comments="Settings for the Dynamite island on MangoWM.",
                        website="https://github.com/xBeurre/dynamite-island",
                        issue_url="https://github.com/xBeurre/dynamite-island/issues").present(self)

    def _open_uri(self, path):
        Gtk.FileLauncher.new(Gio.File.new_for_path(path)).launch(self, None, None)


def main():
    args = sys.argv[1:]
    page = "appearance"
    if "--page" in args and args.index("--page") + 1 < len(args):
        page = args[args.index("--page") + 1]
    app = Adw.Application(application_id="dev.dynamite.settings")
    app.connect("activate", lambda a: (a.get_active_window() or SettingsWindow(a, page)).present())
    return app.run(sys.argv[:1])


if __name__ == "__main__":
    sys.exit(main())
