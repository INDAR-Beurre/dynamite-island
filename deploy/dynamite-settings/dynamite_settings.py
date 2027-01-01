#!/usr/bin/env python3
"""Dynamite Settings — the control panel for the Dynamite island.

Plain-English sections:
  Overview        island / dictation / window-manager status, one-click panel
                  previews, dependency check
  Dictation & Gemini API key (paste / show / save / clear) + service control
  Keyboard        browse all shortcuts, edit the Dynamite ones safely
  Island          look & behaviour (size, motion, clock, theme, wallpaper)
  About

Python 3 + GTK4 (PyGObject), no build step.
"""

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

warnings.filterwarnings("ignore", message=".*is deprecated", category=DeprecationWarning)

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk  # noqa: E402

APP_VERSION = "2.1"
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


CSS = """
window.dynamite { background: #050506; color: #f4f4f5; font-family: Inter, sans-serif; font-size: 14px; }
.dynamite .sidebar { background: #050506; border-right: 1px solid #1c1c20; padding: 20px 14px; }
.dynamite .sidebar list, .dynamite .page, .dynamite .header-card, .dynamite .card,
.dynamite scrolledwindow, .dynamite stack { background: #050506; background-image: none; border: 0; box-shadow: none; }
.dynamite .sidebar row { min-height: 40px; margin-bottom: 4px; padding: 0 12px; border-radius: 20px; color: #a8a8ad; background: transparent; }
.dynamite .sidebar row:hover { background: #111114; color: #f4f4f5; }
.dynamite .sidebar row:selected { background: #24242a; color: #fff; }
.dynamite .sidebar row label { color: inherit; font-weight: 550; }
.dynamite .icon-glyph { color: inherit; min-width: 22px; }
.dynamite .search, .dynamite entry, .dynamite passwordentry, .dynamite button.plain,
.dynamite button.solid, .dynamite button.danger, .dynamite dropdown > button {
  background-image: none; background-color: #111114; color: #f0f0f2; border: 1px solid #34343b;
  border-radius: 18px; min-height: 34px; padding: 0 14px; box-shadow: none; text-shadow: none;
}
.dynamite .search { padding: 0 10px; margin-bottom: 18px; }
.dynamite .brand { padding: 4px 10px 20px; font-size: 19px; font-weight: 760; letter-spacing: -0.4px; }
.dynamite .clock-pill { border: 1px solid #3b3b43; background: #000; border-radius: 48px; font-weight: 700; padding: 0 12px; }
.dynamite .setting-row { min-height: 50px; padding: 9px 0; border: 0; }
.dynamite headerbar { background: #050506; color: white; box-shadow: none; }
.dynamite button.link label { color: #ddd; }
.dynamite combobox button { background: #111114; border: 1px solid #34343b; border-radius: 17px; color: white; }
.dynamite button.plain:hover, .dynamite dropdown > button:hover { background: #1c1c21; border-color: #55555e; }
.dynamite button.solid { background: #f4f4f5; border-color: #f4f4f5; color: #09090b; font-weight: 750; }
.dynamite button.solid:hover { background: #fff; }
.dynamite button.solid:disabled { background: #18181c; border-color: #28282e; color: #77777f; }
.dynamite button.danger, .dynamite .status-error { color: #ffaaaa; }
.dynamite button.danger:hover { border-color: #ffaaaa; }
.dynamite .page { padding: 0 28px 24px; }
.dynamite .header-card { padding: 26px 28px 10px; }
.dynamite .header-title { font-size: 27px; font-weight: 780; color: #f6f6f7; letter-spacing: -0.5px; }
.dynamite .header-sub, .dynamite .hint { color: #9c9ca5; font-size: 13px; }
.dynamite .card { padding: 18px 20px; margin-top: 12px; background: #0c0c0f; border: 1px solid #222228; border-radius: 18px; }
.dynamite .card-title { font-size: 15px; font-weight: 720; color: #f0f0f2; }
.dynamite .row-label { color: #f0f0f2; font-weight: 540; }
.dynamite .row-value { color: #b8b8c0; }
.dynamite .dot { min-width: 7px; min-height: 7px; border-radius: 8px; font-size: 0; }
.dynamite .dot.ok { background: #80d6a0; }
.dynamite .dot.bad { background: #ff9292; }
.dynamite .keycap { font-family: monospace; font-size: 12px; padding: 3px 7px; border: 1px solid #3b3b43; border-radius: 7px; color: #eee; }
.dynamite scale { margin: 4px 0 8px; }
.dynamite scale trough { min-height: 5px; background: #303037; border-radius: 5px; }
.dynamite scale highlight { background: #ededf0; border-radius: 5px; }
.dynamite scale slider { background: #fff; border: 0; min-width: 15px; min-height: 15px; margin: -5px; }
.dynamite switch { background: #38383f; border: 0; border-radius: 999px; }
.dynamite switch:checked { background: #ededf0; }
.dynamite switch:checked slider { background: #131316; }
.dynamite .status-flash { color: #f1f1f3; }
.dynamite .action-footer { background: #08080a; border-top: 1px solid #1e1e23; padding: 12px 24px; }
.dynamite .lock-preview { background: #08080a; border: 1px solid #303038; border-radius: 22px; padding: 34px 18px 24px; min-height: 220px; }
.dynamite .lock-preview-clock { color: #fff; font-weight: 700; letter-spacing: -1px; }
.dynamite .lock-preview-date { color: #dedee3; }
.dynamite .lock-preview-field { background: #17171bd8; border: 1px solid #484852; border-radius: 22px; padding: 11px 22px; color: #f0f0f2; margin-top: 24px; }
.dynamite .pill-badge { background: #17171c; color: #c9c9d0; border-radius: 12px; padding: 4px 10px; font-size: 12px; }
.dynamite button:focus-visible, .dynamite row:focus-visible, .dynamite entry:focus-within,
.dynamite .search:focus-within { outline: 2px solid #f0f0f2; outline-offset: -2px; }
"""


class SettingsWindow(Gtk.ApplicationWindow):
    def __init__(self, app, initial_page="home"):
        super().__init__(application=app, title="Dynamite Settings")
        self.add_css_class("dynamite")
        self.set_default_size(980, 700)
        self.values, self.unknown = load_config()
        self.saved_values = self.values.copy()
        self._building = True
        self._timers = {}
        self._island_sliders = []
        self._island_switches = []
        self._island_combo_refs = []
        self._dyn_widgets = []

        provider = Gtk.CssProvider()
        provider.load_from_data(CSS.encode())
        Gtk.StyleContext.add_provider_for_display(
            self.get_display(), provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)

        root = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
        self.set_child(root)

        # ---- sidebar ----
        side = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        side.add_css_class("sidebar")
        side.set_size_request(198, -1)
        root.append(side)
        brand = Gtk.Label(label="Dynamite", xalign=0)
        brand.add_css_class("brand")
        side.append(brand)
        self.search = Gtk.SearchEntry(placeholder_text="Search")
        self.search.add_css_class("search")
        self.search.connect("search-changed", self._on_search)
        side.append(self.search)
        self.sidebar = Gtk.ListBox()
        self.sidebar.set_selection_mode(Gtk.SelectionMode.SINGLE)
        self.sidebar.connect("row-selected", self._on_row_selected)
        side.append(self.sidebar)

        # ---- pages ----
        self.stack = Gtk.Stack()
        self.stack.set_hexpand(True)
        self.stack.set_hhomogeneous(False)
        self.stack.set_vhomogeneous(False)
        self.stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.stack.set_transition_duration(120)
        right = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        right.append(self.stack)
        root.append(right)

        pages = [
            ("home", "view-grid-symbolic", "Overview", "Services, quick actions and live status."),
            ("island", "preferences-desktop-display-symbolic", "Island", "Size, spacing, clock, theme and wallpaper."),
            ("motion", "preferences-system-time-symbolic", "Motion & interaction", "Spring speed, bounce, hover and menu dwell."),
            ("lock", "dialog-password-symbolic", "Lock screen", "Clock, dimming, unlock hint and safe preview."),
            ("power", "battery-good-symbolic", "Power & caffeine8", "Keep running with the lid closed, for this session only."),
            ("dictation", "audio-input-microphone-symbolic", "Dictation", "Voice typing with Gemini Transcribe 1."),
            ("keys", "input-keyboard-symbolic", "Keyboard", "Manage shortcuts for your island."),
            ("about", "help-about-symbolic", "About", "Version and configuration files."),
        ]
        builders = {
            "home": self._build_home, "dictation": self._build_dictation,
            "keys": self._build_keys, "island": self._build_island,
            "motion": self._build_motion, "lock": self._build_lock,
            "power": self._build_power, "about": self._build_about,
        }
        self.pending_pages = {}
        keywords = {"home": "status displays scaler music health notifications",
                    "island": "width height padding clock wallpaper theme",
                    "motion": "animation speed bounce spring hover wheel dwell timeout",
                    "lock": "lock screen password face howdy dim clock date preview",
                    "power": "lid sleep caffeine caffeine8 battery keep awake",
                    "dictation": "api key microphone speech", "keys": "bindings hotkeys"}
        for name, glyph, title, subtitle in pages:
            self.pending_pages[name] = (title, subtitle, builders[name])
            row = self._sidebar_row(glyph, title)
            row.page_name = name
            row.search_text = " ".join((title, subtitle, keywords.get(name, ""))).lower()
            self.sidebar.append(row)
        selected = self.sidebar.get_row_at_index(0)
        row = selected
        while row is not None:
            if getattr(row, "page_name", "") == initial_page:
                selected = row
                break
            row = row.get_next_sibling()
        self.sidebar.select_row(selected)
        right.append(self._build_footer())
        self._building = False
        self._refresh_timer = GLib.timeout_add_seconds(1, self._refresh_active_page)
        self.connect("close-request", self._stop_refresh)

    def _stop_refresh(self, *_):
        if self._refresh_timer:
            GLib.source_remove(self._refresh_timer)
            self._refresh_timer = None
        return False

    def _refresh_active_page(self):
        page = self.stack.get_visible_child_name()
        if page == "power" and not getattr(self, "_caffeine8_pending", False):
            self._sync_caffeine8_ui(caffeine8_status())
        elif page in ("island", "lock"):
            minute = int(time.time() // 60)
            if minute != getattr(self, "_preview_minute", None):
                self._preview_minute = minute
                self._refresh_clock_preview()
                self._refresh_lock_preview()
        return GLib.SOURCE_CONTINUE

    def _build_footer(self):
        footer = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        footer.add_css_class("action-footer")
        self._island_status = self._status_label()
        self._island_status.set_hexpand(True)
        footer.append(self._island_status)
        revert_b = Gtk.Button(label="Revert")
        revert_b.add_css_class("plain")
        revert_b.connect("clicked", self._revert_island)
        reset_b = Gtk.Button(label="Reset defaults")
        reset_b.add_css_class("plain")
        reset_b.connect("clicked", self._reset_island)
        apply_b = Gtk.Button(label="Apply")
        apply_b.add_css_class("solid")
        apply_b.connect("clicked", self._apply_island)
        apply_b.set_sensitive(False)
        self.apply_button = apply_b
        footer.append(revert_b)
        footer.append(reset_b)
        footer.append(apply_b)
        return footer

    def _make_page(self, name, title, subtitle):
        body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        page.add_css_class("page")
        card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        card.add_css_class("header-card")
        heading = Gtk.Label(label=title, xalign=0)
        heading.add_css_class("header-title")
        card.append(heading)
        sub = Gtk.Label(label=subtitle, xalign=0)
        sub.add_css_class("header-sub")
        card.append(sub)
        body.append(card)
        scroller = Gtk.ScrolledWindow(vexpand=True)
        scroller.set_child(page)
        scroller.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        body.append(scroller)
        self.stack.add_named(body, name)
        return page

    def _sidebar_row(self, glyph, label):
        box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        g = Gtk.Image.new_from_icon_name(glyph)
        g.add_css_class("icon-glyph")
        box.append(g)
        box.append(Gtk.Label(label=label, xalign=0))
        row = Gtk.ListBoxRow()
        row.set_child(box)
        row.search_text = label.lower()
        return row

    def _card(self, title):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        box.add_css_class("card")
        lab = Gtk.Label(label=title, xalign=0)
        lab.add_css_class("card-title")
        box.append(lab)
        return box

    def _dot(self, ok):
        lab = Gtk.Box(valign=Gtk.Align.CENTER, halign=Gtk.Align.CENTER)
        lab.add_css_class("dot")
        lab.add_css_class("ok" if ok else "bad")
        return lab

    def _status_label(self):
        lab = Gtk.Label(label="", xalign=0, wrap=True)
        lab.add_css_class("hint")
        return lab

    def flash(self, label, text, ok=True):
        old = self._timers.pop(id(label), 0)
        if old:
            GLib.source_remove(old)
        label.set_label(text)
        label.remove_css_class("status-flash")
        label.remove_css_class("status-error")
        label.add_css_class("status-flash" if ok else "status-error")
        self._timers[id(label)] = GLib.timeout_add(3000, self._flash_clear, label)

    def _flash_clear(self, label):
        sid = self._timers.pop(id(label), 0)
        if sid:
            GLib.source_remove(sid)
        label.remove_css_class("status-flash")
        label.remove_css_class("status-error")
        return GLib.SOURCE_REMOVE

    # ---------- Overview ----------
    def _build_home(self, page):
        outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        outer.append(self._status_card())
        outer.append(self._quick_actions_card())
        dependencies = Gtk.Expander(label="System tools")
        dependencies.set_child(self._deps_card())
        outer.append(dependencies)
        page.append(outer)

    def _status_card(self):
        card = self._card("Services")
        self._status_rows = {}
        for key, label in (("island", "Dynamite Island"),
                           ("wm", "MangoWM"),
                           ("caffeine8", "caffeine8"),
                           ("dictation", "Voice dictation")):
            row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
            dot = self._dot(True)
            name = Gtk.Label(label=label, xalign=0)
            name.add_css_class("row-label")
            name.set_hexpand(True)
            txt = Gtk.Label(label="…", xalign=1)
            txt.add_css_class("row-value")
            row.append(dot)
            row.append(name)
            row.append(txt)
            card.append(row)
            self._status_rows[key] = (dot, txt)
        btn = Gtk.Button(label="Refresh status")
        btn.add_css_class("plain")
        btn.set_halign(Gtk.Align.START)
        btn.connect("clicked", lambda *_: self._refresh_status())
        card.append(btn)
        return card

    def _refresh_status(self):
        island = island_running()
        wm = subprocess.run(["pgrep", "-x", "mango"],
                            capture_output=True).returncode == 0
        dicting = dictation_running()
        caffeine = caffeine8_status()
        states = {
            "island": (island, "Running" if island else "Stopped"),
            "wm": (wm, "Running" if wm else "Not running"),
            "caffeine8": (caffeine == "on", "On · lid stays awake" if caffeine == "on"
                          else "Off · normal sleep" if caffeine == "off"
                          else caffeine.capitalize()),
            "dictation": (dicting, "Ready  ·  Super + D" if dicting else "Stopped"),
        }
        for key, (dot, txt) in self._status_rows.items():
            ok, text = states[key]
            dot.remove_css_class("ok")
            dot.remove_css_class("bad")
            dot.add_css_class("ok" if ok else "bad")
            txt.set_label(text)

    def _quick_actions_card(self):
        card = self._card("Quick access")
        grid = Gtk.Grid(column_spacing=8, row_spacing=8, column_homogeneous=True)
        panels = [("launcher", "Launcher"), ("clipboard", "Clipboard"),
                  ("music", "Music"), ("themes", "Themes"),
                  ("wallpaper", "Wallpapers"), ("controlcenter", "Control center"),
                  ("calendar", "Calendar"), ("power", "Power"),
                  ("notifications", "Notifications"), ("displays", "Displays"),
                  ("lock-preview", "Lock preview")]
        for i, (word, label) in enumerate(panels):
            b = Gtk.Button(label=label)
            b.add_css_class("plain")
            b.connect("clicked", lambda _b, w=word, l=label: self._show_panel(w, l))
            grid.attach(b, i % 2, i // 2, 1, 1)
        card.append(grid)
        self._home_status = self._status_label()
        card.append(self._home_status)
        return card

    def _show_panel(self, word, label):
        if word == "lock-preview":
            self._preview_lock()
            return
        if word == "displays":
            command = [os.path.join(HOME, ".local", "bin", "scaler")]
            try:
                subprocess.Popen(command, start_new_session=True)
            except OSError:
                self.flash(self._island_status, f"Could not open {label}.", ok=False)
            return
        if not island_running():
            self.flash(self._island_status,
                       "The island is not running, so there is nowhere to open it.",
                       ok=False)
            return
        try:
            subprocess.run([ISLAND_BIN, word],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                           timeout=3, check=True)
            self.flash(self._island_status, f"{label} panel opened on the island.")
        except Exception:
            self.flash(self._island_status, f"Could not open {label}.", ok=False)

    def _deps_card(self):
        card = self._card("Dependency check")
        tools = [
            ("mmsg", "App-to-app messages the island uses"),
            ("wpctl", "Volume control"),
            ("brightnessctl", "Screen brightness"),
            ("playerctl", "Music player controls"),
            ("swaync-client", "Notifications"),
            ("cliphist", "Clipboard history"),
            ("wtype", "Types text into apps for you"),
            ("mango", "The window manager itself"),
        ]
        for name, desc in tools:
            ok = shutil.which(name) is not None
            row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
            row.append(self._dot(ok))
            row.append(Gtk.Label(label=name, xalign=0))
            d = Gtk.Label(label=desc if ok else f"{desc} — not found on this system",
                          xalign=0)
            d.add_css_class("row-value")
            d.set_hexpand(True)
            row.append(d)
            card.append(row)
        return card

    # ---------- Dictation & API key ----------
    def _build_dictation(self, page):
        svc = self._card("Dictation service")
        row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self._dict_dot = self._dot(True)
        self._dict_state = Gtk.Label(label="…", xalign=0)
        self._dict_state.add_css_class("row-label")
        self._dict_state.set_hexpand(True)
        row.append(self._dict_dot)
        row.append(self._dict_state)
        svc.append(row)
        hint = Gtk.Label(
            label="Hold Super + D to speak. Release to type the transcript into the focused app.",
            xalign=0, wrap=True)
        hint.add_css_class("hint")
        svc.append(hint)
        self._dict_btn = Gtk.Button(label="Restart dictation")
        self._dict_btn.add_css_class("solid")
        self._dict_btn.set_halign(Gtk.Align.START)
        self._dict_btn.connect("clicked", self._dictation_action)
        svc.append(self._dict_btn)
        page.append(svc)

        key = self._card("Gemini API key")
        entry_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self._key_entry = Gtk.Entry(visibility=False)
        self._key_entry.set_hexpand(True)
        self._key_entry.set_placeholder_text("Paste your Gemini API key here")
        self._key_entry.connect("changed", lambda *_: self._update_key_status())
        eye = Gtk.Button(label="Show")
        eye.add_css_class("plain")
        eye.set_valign(Gtk.Align.CENTER)
        eye.connect("clicked", self._toggle_key_visibility)
        entry_row.append(self._key_entry)
        entry_row.append(eye)
        key.append(entry_row)
        self._key_status = self._status_label()
        key.append(self._key_status)
        link = Gtk.LinkButton(uri="https://aistudio.google.com/api-keys",
                              label="Get a Gemini API key from Google AI Studio")
        link.set_halign(Gtk.Align.START)
        key.append(link)
        btns = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        save_b = Gtk.Button(label="Save key")
        save_b.add_css_class("solid")
        save_b.connect("clicked", self._save_key)
        clear_b = Gtk.Button(label="Clear key")
        clear_b.add_css_class("danger")
        clear_b.connect("clicked", self._clear_key)
        btns.append(save_b)
        btns.append(clear_b)
        key.append(btns)
        note = Gtk.Label(
            label=f"Stored on this machine only (~/.config/static-dictation/gemini_api_key, "
                  "permissions 600). It is never logged or printed.",
            xalign=0, wrap=True)
        note.add_css_class("hint")
        key.append(note)
        page.append(key)
        page.append(Gtk.Box(vexpand=True))

        self._key_entry.set_text(read_api_key())

    def _toggle_key_visibility(self, btn):
        vis = self._key_entry.get_visibility()
        self._key_entry.set_visibility(not vis)
        btn.set_label("Hide" if not vis else "Show")

    def _refresh_dictation_ui(self):
        running = dictation_running()
        self._dict_dot.remove_css_class("ok")
        self._dict_dot.remove_css_class("bad")
        self._dict_dot.add_css_class("ok" if running else "bad")
        if running:
            self._dict_state.set_label("Running — hold Super + D to talk")
            self._dict_btn.set_label("Restart dictation")
        else:
            self._dict_state.set_label(
                "Stopped" + (" (the service will restart it shortly)"
                             if dictation_supervisor_running() else ""))
            self._dict_btn.set_label("Start dictation")
        self._update_key_status()

    def _update_key_status(self):
        text = self._key_entry.get_text().strip()
        if text and text != read_api_key():
            self.flash(self._key_status,
                       f"New key ready to save ({len(text)} characters — not stored "
                       "until you press Save key).")
        else:
            self._key_status.set_label(api_key_info())

    def _dictation_action(self, _btn):
        was_running = dictation_running()
        if was_running:
            restart_dictation_binary()
            self.flash(self._key_status,
                       "Restarting — the service brings it back in about a second.")
        else:
            start_dictation_service()
            self.flash(self._key_status, "Starting dictation service…")
        self._refresh_dictation_dot_only()
        GLib.timeout_add(1500, self._dictation_status_timer)

    def _dictation_status_timer(self):
        self._refresh_dictation_ui()
        return GLib.SOURCE_REMOVE

    def _refresh_dictation_dot_only(self):
        running = dictation_running()
        self._dict_dot.remove_css_class("ok")
        self._dict_dot.remove_css_class("bad")
        self._dict_dot.add_css_class("ok" if running else "bad")
        self._dict_btn.set_label("Restart dictation" if running else "Start dictation")

    def _save_key(self, _btn):
        key = self._key_entry.get_text().strip()
        if not key:
            self.flash(self._key_status, "Paste a key first (or use Clear key).",
                       ok=False)
            return
        save_api_key(key)
        restart_dictation_binary()  # supervisor re-reads the key on start
        self._refresh_dictation_ui()
        self.flash(self._key_status, "Key saved and dictation restarted with it.")

    def _clear_key(self, _btn):
        clear_api_key()
        self._key_entry.set_text("")
        restart_dictation_binary()
        self._refresh_dictation_ui()
        self.flash(self._key_status,
                   "Key removed — dictation will not transcribe until you add one.")

    # ---------- Keyboard ----------
    def _build_keys(self, page):
        card = self._card("Island shortcuts")
        hint = Gtk.Label(
            label="Super is the Windows key. Other desktop shortcuts stay unchanged.",
            xalign=0, wrap=True)
        hint.add_css_class("hint")
        card.append(hint)
        self._dyn_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        card.append(self._dyn_box)
        add_b = Gtk.Button(label="+ Add shortcut")
        add_b.add_css_class("plain")
        add_b.set_halign(Gtk.Align.START)
        add_b.connect("clicked", lambda *_: self._dyn_row("SUPER+C",
                                                           ACTION_CMD["launcher"]))
        card.append(add_b)
        page.append(card)

        exp = Gtk.Expander(label="Show all shortcuts (read-only)")
        inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        inner.add_css_class("card")
        for keycap, desc in parse_all_shortcuts():
            row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
            cap = Gtk.Label(label=keycap, xalign=0)
            cap.add_css_class("keycap")
            cap.set_valign(Gtk.Align.CENTER)
            d = Gtk.Label(label=desc, xalign=0)
            d.add_css_class("row-value")
            row.append(cap)
            row.append(d)
            inner.append(row)
        exp.set_child(inner)
        page.append(exp)

        btns = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        save_b = Gtk.Button(label="Save shortcuts")
        save_b.add_css_class("solid")
        save_b.connect("clicked", self._save_keys_ui)
        reset_b = Gtk.Button(label="Revert changes")
        reset_b.add_css_class("plain")
        reset_b.connect("clicked", lambda *_: self._rebuild_dyn_rows(""))
        btns.append(save_b)
        btns.append(reset_b)
        page.append(btns)
        self._keys_status = self._status_label()
        page.append(self._keys_status)
        page.append(Gtk.Box(vexpand=True))
        self._rebuild_dyn_rows("")

    def _dyn_row(self, combo_text, cmd):
        row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        entry = Gtk.Entry()
        entry.set_text(combo_text)
        entry.set_size_request(130, -1)
        entry.set_tooltip_text("Key combo, e.g.  SUPER + M   (Super/Alt/Ctrl/Shift + key)")
        combo_box = Gtk.ComboBoxText()
        combo_box.append_text("Custom command…")
        known = next((i + 1 for i, (w, _) in enumerate(ACTIONS)
                      if ACTION_CMD[w] == cmd or cmd.endswith("/dynamite-rust " + w)), -1)
        for _, label in ACTIONS:
            combo_box.append_text(label)
        combo_box.set_active(known if known >= 0 else 0)
        cmd_entry = Gtk.Entry()
        cmd_entry.set_text(cmd if known < 0 else "")
        cmd_entry.set_hexpand(True)
        cmd_entry.set_visible(known < 0)
        cmd_entry.set_placeholder_text("Command to run, e.g. foot")
        combo_box.connect("changed",
                          lambda cb: cmd_entry.set_visible(cb.get_active() == 0))
        rem = Gtk.Button(label="✕")
        rem.add_css_class("plain")
        rem.set_tooltip_text("Remove this shortcut")
        row.append(entry)
        row.append(combo_box)
        row.append(cmd_entry)
        row.append(rem)
        self._dyn_box.append(row)
        ref = (entry, combo_box, cmd_entry, row)
        self._dyn_widgets.append(ref)
        rem.connect("clicked", lambda *_b, r=ref: self._drop_dyn_row(r))

    def _drop_dyn_row(self, ref):
        self._dyn_box.remove(ref[3])
        if ref in self._dyn_widgets:
            self._dyn_widgets.remove(ref)

    def _rebuild_dyn_rows(self, status=""):
        for ref in list(self._dyn_widgets):
            self._drop_dyn_row(ref)
        for row in parse_dynamite_lines():
            self._dyn_row(row["combo"], row["cmd"])
        self._keys_status.set_label(status)

    def _collect_dyn_rows(self):
        rows = []
        for entry, combo_box, cmd_entry, _row in self._dyn_widgets:
            active = combo_box.get_active()
            if active > 0:
                word = ACTIONS[active - 1][0]
                rows.append({"combo": entry.get_text(), "cmd": ACTION_CMD[word],
                             "raw": ""})
            else:
                cmd = cmd_entry.get_text().strip()
                if cmd:
                    rows.append({"combo": entry.get_text(), "cmd": cmd, "raw": ""})
        return rows

    def _save_keys_ui(self, _btn):
        result = save_shortcuts(self._collect_dyn_rows())
        if result.startswith("Saved"):
            self._rebuild_dyn_rows()
            self.flash(self._keys_status,
                      result + " — reload MangoWM (Super + R) to make it live.")
        else:
            self.flash(self._keys_status, result, ok=False)

    # ---------- Island ----------
    def _build_island(self, page):
        self._island_clock_preview = Gtk.Label(halign=Gtk.Align.CENTER)
        self._island_clock_preview.add_css_class("clock-pill")
        page.append(self._island_clock_preview)
        page.append(self._island_controls_card())
        page.append(self._island_theme_card())

    def _build_motion(self, page):
        card = self._card("Motion and bounce")
        controls = [
            ("slider", "anim_ms", "Animation time",
             "Base opening time in milliseconds. 160 is calibrated; 0 is instant."),
            ("slider", "motion_energy", "Spring energy",
             "Lower is calm and damped, higher is bouncier and more liquid."),
            ("slider", "menu_dwell_sec", "Auto-close after a click",
             "Seconds before an idle menu closes. 0 disables automatic closing."),
            ("switch", "hover_open", "Open panels on hover",
             "Touching the island opens the selected panel without a click."),
            ("switch", "scroll_cycle", "Mouse wheel cycles panels",
             "Scroll over the island to move through every menu."),
        ]
        for ctrl in controls:
            card.append(self._make_control(ctrl))
        card.append(self._combo_control("Panel opened on hover",
                                        [("", "Default (control center)")]
                                        + list(HOVER_STATES),
                                        "hover_state"))
        note = Gtk.Label(
            label="Changes are retargeted live, even while a panel is still moving. "
                  "Menu switches cancel the previous auto-close timer.",
            xalign=0, wrap=True)
        note.add_css_class("hint")
        card.append(note)
        page.append(card)

    def _build_lock(self, page):
        preview = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        preview.add_css_class("lock-preview")
        self._preview_style = Gtk.CssProvider()
        preview.get_style_context().add_provider(
            self._preview_style, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION + 1)
        self._lock_preview_clock = Gtk.Label(halign=Gtk.Align.CENTER)
        self._lock_preview_clock.add_css_class("lock-preview-clock")
        preview.append(self._lock_preview_clock)
        self._lock_preview_date = Gtk.Label(halign=Gtk.Align.CENTER)
        self._lock_preview_date.add_css_class("lock-preview-date")
        preview.append(self._lock_preview_date)
        self._lock_preview_field = Gtk.Label(label="Unlock Surface",
                                             halign=Gtk.Align.CENTER)
        self._lock_preview_field.add_css_class("lock-preview-field")
        preview.append(self._lock_preview_field)
        page.append(preview)

        card = self._card("Lock appearance")
        for ctrl in [
            ("slider", "lock_dim", "Wallpaper dimming",
             "Darkens the wallpaper behind the native lock text."),
            ("slider", "lock_clock_size", "Clock size",
             "Native Hyprlock text size. Crisp at every display scale."),
            ("switch", "lock_show_date", "Show date",
             "Adds a live date line beneath the clock."),
            ("switch", "lock_show_hint", "Show unlock hint",
             "Shows a subtle prompt inside the password field."),
        ]:
            card.append(self._make_control(ctrl))
        page.append(card)

        actions = self._card("Try it safely")
        row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        preview_b = Gtk.Button(label="Preview for 6 seconds")
        preview_b.add_css_class("plain")
        preview_b.connect("clicked", self._preview_lock)
        lock_b = Gtk.Button(label="Lock now")
        lock_b.add_css_class("solid")
        lock_b.connect("clicked", self._lock_now)
        row.append(preview_b)
        row.append(lock_b)
        actions.append(row)
        note = Gtk.Label(
            label="Both actions save your settings. Preview leaves your desktop unlocked. "
                  "Lock now requires your face or password to return.",
            xalign=0, wrap=True)
        note.add_css_class("hint")
        actions.append(note)
        page.append(actions)

    def _build_power(self, page):
        page.append(self._caffeine8_row())
        note = self._card("What changes")
        for text in (
            "On: caffeine8 keeps the display and computer awake when the lid closes. "
            "The lease belongs only to this running island process.",
            "Off: releasing the lease restores your existing lid, sleep and fast-wake "
            "setup. No system policy file, drop-in or idle timer is edited.",
            "This is session-scoped on purpose. Logging out or stopping the island "
            "always releases it, so a crash cannot leave the lid override behind.",
        ):
            lab = Gtk.Label(label=text, xalign=0, wrap=True)
            lab.add_css_class("hint")
            note.append(lab)
        page.append(note)

    def _island_controls_card(self):
        card = self._card("Size and behaviour")
        controls = [
            ("slider", "collapsed_width", "Pill width",
             "How wide the island is when closed"),
            ("slider", "bar_height", "Pill height", "Thickness of the pill"),
            ("slider", "gap_top", "Gap from the top",
             "Space between the screen edge and the pill"),
            ("slider", "expanded_height", "Panel height",
             "Taller or shorter open panels"),
            ("slider", "inner_padding", "Inner padding",
             "Breathing room inside the panels"),
            ("switch", "clock_24h", "24-hour clock",
             "Also controls the clock and date format on the lock screen."),
        ]
        for ctrl in controls:
            card.append(self._make_control(ctrl))
        self._refresh_clock_preview()
        return card

    def _refresh_clock_preview(self):
        if not getattr(self, "_island_clock_preview", None):
            return
        now = GLib.DateTime.new_now_local()
        fmt = "%H:%M" if self.values.get("clock_24h", 1) else "%I:%M %p"
        self._island_clock_preview.set_label(now.format(fmt))
        self._island_clock_preview.set_size_request(min(400, int(self.values["collapsed_width"])),
                                                    int(self.values["bar_height"]))

    def _island_theme_card(self):
        card = self._card("Look — theme and wallpaper")
        card.append(self._combo_control("Menu style", STYLES, "style"))
        card.append(self._combo_control("Island theme", self._theme_options(),
                                        "theme"))
        wallpaper = Gtk.Button(label="Browse wallpapers on the island")
        wallpaper.add_css_class("plain")
        wallpaper.connect("clicked", lambda _btn: self._show_panel("wallpaper", "Wallpaper"))
        card.append(wallpaper)
        hint = Gtk.Label(label="Applied when you press Apply — the island reloads "
                               "and re-skins itself.", xalign=0, wrap=True)
        hint.add_css_class("hint")
        card.append(hint)
        return card

    def _theme_options(self):
        opts = [("", "Default"), ("auto", "Automatic from wallpaper"),
                ("obsidian", "Solid black")]
        try:
            with open(LIB_THEMES, encoding="utf-8") as fh:
                opts += [(n, n) for n in json.load(fh)["themes"] if n not in ("auto", "obsidian")]
        except Exception:
            pass
        cur = self.values.get("theme", "")
        if cur and not any(n == cur for n, _ in opts):
            opts.append((cur, f"{cur} (current)"))
        return opts

    def _combo_control(self, label, options, key):
        head = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        lab = Gtk.Label(label=label, xalign=0)
        lab.add_css_class("row-label")
        lab.set_hexpand(True)
        head.append(lab)
        combo = Gtk.ComboBoxText()
        current = self.values.get(key, "")
        active = 0
        for i, (value, text) in enumerate(options):
            combo.append(value, text)
            if value == current:
                active = i
        combo.set_active(active)
        combo.set_hexpand(True)
        combo.connect("changed", self._on_combo, key)
        head.append(combo)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        box.append(head)
        self._island_combo_refs.append((key, combo))
        return box

    def _on_combo(self, combo, key):
        self.values[key] = combo.get_active_id() or ""
        self._mark_island_dirty(True)

    def _make_control(self, ctrl):
        kind, key, label, hint = ctrl
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        box.add_css_class("setting-row")
        top = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
        lab = Gtk.Label(label=label, xalign=0)
        lab.add_css_class("row-label")
        lab.set_hexpand(True)
        top.append(lab)
        box.append(top)
        if kind == "slider":
            _, _, lo, hi, step = KEYS[key]
            val = Gtk.Label(label=str(int(self.values[key])), xalign=1, width_chars=5)
            val.add_css_class("row-value")
            top.append(val)
            adj = Gtk.Adjustment(value=float(self.values[key]), lower=lo,
                                 upper=hi, step_increment=step,
                                 page_increment=step * 10)
            scale = Gtk.Scale(orientation=Gtk.Orientation.HORIZONTAL,
                              adjustment=adj)
            scale.set_draw_value(False)
            scale.set_hexpand(True)
            scale.connect("value-changed", self._on_slider, key, val)
            box.append(scale)
            self._island_sliders.append((key, scale, val))
        else:
            sw = Gtk.Switch()
            sw.set_active(bool(self.values[key]))
            sw.set_valign(Gtk.Align.CENTER)
            sw.connect("notify::active", self._on_switch, key)
            top.append(sw)
            self._island_switches.append((key, sw))
        if hint:
            h = Gtk.Label(label=hint, xalign=0, wrap=True)
            h.add_css_class("hint")
            box.append(h)
        return box

    def _on_slider(self, scale, key, val_label):
        v = int(round(scale.get_value()))
        val_label.set_label(str(v))
        self.values[key] = v
        if key in ("bar_height", "collapsed_width"):
            self._refresh_clock_preview()
        if key.startswith("lock_"):
            self._refresh_lock_preview()
        self._mark_island_dirty(True)

    def _on_switch(self, switch, _pspec, key):
        self.values[key] = bool(switch.get_active())
        if key == "clock_24h":
            self._refresh_clock_preview()
            self._refresh_lock_preview()
        elif key.startswith("lock_"):
            self._refresh_lock_preview()
        self._mark_island_dirty(True)

    def _mark_island_dirty(self, dirty):
        if not dirty:
            self.saved_values = self.values.copy()
        if hasattr(self, "apply_button"):
            self.apply_button.set_sensitive(self.values != self.saved_values)

    def _caffeine8_row(self):
        card = self._card("Session lid control")
        top = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)
        label_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        label_box.set_hexpand(True)
        lab = Gtk.Label(label="caffeine8", xalign=0)
        lab.add_css_class("row-label")
        label_box.append(lab)
        desc = Gtk.Label(label="Keep the Surface and display awake with the lid closed", xalign=0)
        desc.add_css_class("hint")
        label_box.append(desc)
        top.append(label_box)
        sw = Gtk.Switch()
        sw.set_valign(Gtk.Align.CENTER)
        top.append(sw)
        card.append(top)
        self._caffeine8_status = Gtk.Label(xalign=0, wrap=True)
        self._caffeine8_status.add_css_class("hint")
        card.append(self._caffeine8_status)
        self._caffeine8_switch = sw
        self._caffeine8_syncing = False
        sw.connect("notify::active", self._on_caffeine8)
        self._sync_caffeine8_ui(caffeine8_status())
        return card

    def _sync_caffeine8_ui(self, status):
        self._caffeine8_syncing = True
        self._caffeine8_switch.set_active(status == "on")
        self._caffeine8_switch.set_sensitive(island_running() and status != "starting")
        self._caffeine8_syncing = False
        messages = {
            "on": "On — closing the lid keeps the Surface and display running.",
            "off": "Off — closing the lid follows your optimized sleep and wake setup.",
            "starting": "Starting the session-only lid inhibitor…",
            "unavailable": "Unavailable — the desktop denied the request. Try again from your local session.",
        }
        self._caffeine8_status.set_label(messages.get(status, messages["off"]) if island_running()
                                        else "Start Dynamite Island to use caffeine8.")

    def _on_caffeine8(self, switch, _pspec):
        if self._caffeine8_syncing:
            return
        self._caffeine8_pending = True
        desired = bool(switch.get_active())
        switch.set_sensitive(False)
        self._caffeine8_status.set_label("Applying caffeine8…")
        def worker():
            result = set_caffeine8(desired)
            GLib.idle_add(self._caffeine8_done, result)
        threading.Thread(target=worker, daemon=True).start()

    def _caffeine8_done(self, status):
        self._caffeine8_pending = False
        self._sync_caffeine8_ui(status)
        return GLib.SOURCE_REMOVE

    def _refresh_lock_preview(self):
        clock = getattr(self, "_lock_preview_clock", None)
        if clock is None:
            return
        now = GLib.DateTime.new_now_local()
        fmt = "%H:%M" if self.values.get("clock_24h", 1) else "%I:%M %p"
        clock.set_label(now.format(fmt))
        size = int(self.values.get("lock_clock_size", 196))
        pt = max(25, min(58, round(size * 0.22)))
        self._lock_preview_clock.set_markup(
            f'<span size="{pt * 1024}" weight="700">{now.format(fmt)}</span>')
        if self.values.get("lock_show_date", 1):
            self._lock_preview_date.set_label(now.format("%A, %B %-d"))
            self._lock_preview_date.set_visible(True)
        else:
            self._lock_preview_date.set_visible(False)
        hint = self.values.get("lock_show_hint", 1)
        self._lock_preview_field.set_label("Unlock Surface" if hint else " ")
        self._lock_preview_field.set_size_request(180, -1)
        dim = int(self.values.get("lock_dim", 52))
        shade = max(8, min(96, round(80 * (1 - dim / 100))))
        self._preview_style.load_from_data(
            f".lock-preview {{ background-color: rgb({shade},{shade},{shade + 3}); }}".encode())
        self._lock_preview_clock.set_tooltip_text(f"Wallpaper dimming: {dim}%")

    def _save_before_lock_action(self):
        save_config(self.values, self.unknown)
        poke_reload()
        self.saved_values = self.values.copy()
        self._mark_island_dirty(False)

    def _preview_lock(self, _btn=None):
        if not island_running():
            self.flash(self._island_status,
                       "Start Dynamite Island before previewing the lock screen.", ok=False)
            return
        try:
            self._save_before_lock_action()
            subprocess.run([ISLAND_BIN, "lock-preview"], stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL, timeout=3, check=True)
        except (OSError, subprocess.SubprocessError):
            self.flash(self._island_status, "Could not open the preview.", ok=False)
            return
        self.flash(self._island_status, "The preview closes in 6 seconds.")

    def _lock_now(self, _btn=None):
        if not island_running():
            self.flash(self._island_status,
                       "Start Dynamite Island before locking the session.", ok=False)
            return
        try:
            self._save_before_lock_action()
            subprocess.Popen([ISLAND_BIN, "lockscreen"], start_new_session=True,
                             stdin=subprocess.DEVNULL)
            self.flash(self._island_status,
                       "Lock requested. Unlock with Howdy or your login password.")
        except (OSError, subprocess.SubprocessError):
            self.flash(self._island_status, "Could not start the lock screen.", ok=False)

    def _apply_island(self, _btn):
        save_config(self.values, self.unknown)
        poke_reload()
        self._mark_island_dirty(False)
        self._refresh_lock_preview()
        self.flash(
            self._island_status,
            "Saved — the island reloaded with the new settings"
            if island_running() else
            "Saved — the island will pick them up next time it starts")

    def _reset_island(self, _btn):
        for k, d in DEFAULTS.items():
            self.values[k] = d
        self._sync_island_widgets()
        self._mark_island_dirty(True)
        self.flash(self._island_status, "Defaults ready to apply.")

    def _revert_island(self, _btn):
        self.values, self.unknown = load_config()
        self._sync_island_widgets()
        self._mark_island_dirty(False)
        self.flash(self._island_status, "Reverted to the saved configuration.")

    def _sync_island_widgets(self):
        for key, scale, val in self._island_sliders:
            scale.set_value(float(self.values[key]))
            val.set_label(str(int(self.values[key])))
        for key, sw in self._island_switches:
            sw.set_active(bool(self.values[key]))
        for key, combo in self._island_combo_refs:
            combo.set_active_id(self.values.get(key, ""))
        self._refresh_clock_preview()
        self._refresh_lock_preview()

    # ---------- About ----------
    def _build_about(self, page):
        card = self._card(f"Dynamite Settings v{APP_VERSION}")
        lines = [
            "GTK4, Python, no install. Controls the Rust island (dynamite-rust) "
            "on your MangoWM desktop: launcher, clipboard, music, themes, "
            "wallpapers and lockscreen.",
            f"Island config: {CONFIG_PATH}",
            f"Keyboard config: {BIND_PATH}",
            f"Gemini key: ~/.config/static-dictation/gemini_api_key",
        ]
        for text in lines:
            lab = Gtk.Label(label=text, xalign=0, wrap=True)
            lab.add_css_class("row-value")
            card.append(lab)
        running = island_running()
        state = Gtk.Label(label="Island: running" if running
                          else "Island: not running", xalign=0)
        state.add_css_class("row-label")
        card.append(state)
        self._about_status = self._status_label()
        card.append(self._about_status)
        btn = Gtk.Button(label="Reload island now")
        btn.add_css_class("plain")
        btn.set_halign(Gtk.Align.START)
        btn.connect("clicked", lambda *_: self._reload_about())
        card.append(btn)
        page.append(card)
        page.append(Gtk.Box(vexpand=True))

    def _reload_about(self):
        running = island_running()
        if running:
            poke_reload()
        self.flash(self._about_status,
                   "Island reloaded." if running
                   else "Island is not running — nothing to reload.",
                   ok=running)

    # ---------- navigation ----------
    def _on_row_selected(self, _box, row):
        if row is None:
            return
        if row.page_name in self.pending_pages:
            title, subtitle, build = self.pending_pages.pop(row.page_name)
            build(self._make_page(row.page_name, title, subtitle))
        self.stack.set_visible_child_name(row.page_name)
        if row.page_name == "home":
            self._refresh_status()
        elif row.page_name == "dictation":
            self._refresh_dictation_ui()
        elif row.page_name == "lock":
            self._refresh_lock_preview()
        elif row.page_name == "power":
            self._sync_caffeine8_ui(caffeine8_status())

    def _on_search(self, entry):
        text = entry.get_text().lower()
        child = self.sidebar.get_first_child()
        first = None
        while child is not None:
            child.set_visible(not text or text in child.search_text)
            if first is None and child.get_visible():
                first = child
            child = child.get_next_sibling()
        if text and first:
            self.sidebar.select_row(first)


def main():
    page = "home"
    args = sys.argv[1:]
    if "--page" in args:
        index = args.index("--page")
        if index + 1 < len(args):
            page = args[index + 1]
    app = Gtk.Application(application_id="dev.dynamite.settings")
    app.connect("activate", lambda a: SettingsWindow(a, page).present())
    return app.run(sys.argv[:1])


if __name__ == "__main__":
    sys.exit(main())
