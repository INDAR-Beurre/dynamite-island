<div align="center">

# 🏝️ Dynamite Island

**A lightweight Wayland Dynamic Island written in pure Rust.**  
Single Rust binary · Direct `wlr-layer-shell` · Zero GTK / Qt / QML in the island · [Surface RAM measurements](#measurement)

[![Rust](https://img.shields.io/badge/Rust-1.88%2B-orange?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Wayland](https://img.shields.io/badge/Wayland-wlr--layer--shell-blue?style=for-the-badge&logo=wayland&logoColor=white)](https://wayland.freedesktop.org/)
[![MangoWM](https://img.shields.io/badge/MangoWM-0.18.3-purple?style=for-the-badge)](https://github.com/DreamMaoMao/mangowc)
[![RAM](https://img.shields.io/badge/RAM-Surface%20benchmarks-brightgreen?style=for-the-badge)](#measurement)
[![Fonts](https://img.shields.io/badge/Fonts-SIL%20OFL%201.1-lightgrey?style=for-the-badge)](#licence)

</div>

> [!WARNING]
> **MangoWM Only:** Dynamite Island is built and tested specifically for **MangoWM** (`0.18.3`). Workspace tracking (`mmsg`), display scaling (`~/.config/mango/monitor.conf`), wallpaper frost, and all dotfiles below target MangoWM. Other `wlr-layer-shell` compositors are **not supported**.

---

## 📸 Screenshots

| Collapsed Pill | Brightness / Volume OSD |
| :---: | :---: |
| ![Collapsed Pill](assets/screenshots/collapsed.png) | ![Brightness OSD](assets/screenshots/osd-brightness.png) |

| Control Center | Notifications |
| :---: | :---: |
| ![Control Center](assets/screenshots/controlcenter.png) | ![Notifications](assets/screenshots/notifications.png) |

| Music | Calendar |
| :---: | :---: |
| ![Music](assets/screenshots/music.png) | ![Calendar](assets/screenshots/calendar.png) |

| Scale shortcut | Clipboard |
| :---: | :---: |
| ![Display Scaler](assets/screenshots/scaler-click.png) | ![Clipboard](assets/screenshots/clipboard.png) |

| Themes | Wallpapers |
| :---: | :---: |
| ![Themes](assets/screenshots/themes.png) | ![Wallpapers](assets/screenshots/wallpapers.png) |

| App Launcher | Power & Lock |
| :---: | :---: |
| ![App Launcher](assets/screenshots/launcher.png) | ![Power Menu](assets/screenshots/power.png) |
| Settings — Appearance | Settings — Shortcuts |
| :---: | :---: |
| ![Appearance settings](assets/screenshots/settings-appearance.png) | ![Shortcut settings](assets/screenshots/settings-shortcuts.png) |
| Settings — Island | Settings — Motion and menus |
| :---: | :---: |
| ![Island settings](assets/screenshots/settings-island.png) | ![Motion settings](assets/screenshots/settings-motion.png) |
| Lock screen | Display Scaler |
| :---: | :---: |
| ![Lock screen](assets/screenshots/lockscreen.png) | ![Display Scaler](assets/screenshots/scaler-click.png) |

---

## ⚡ One-Line Install

On **Arch / Artix** (with MangoWM):

```sh
curl -fsSL https://raw.githubusercontent.com/INDAR-Beurre/dynamite-island/main/install.sh | bash
```

> **What it does:** Checks build tools, clones into `~/.local/share/dynamite-island`, compiles both release binaries (`dynamite-rust` + `static-dictation`), and runs `./deploy/install.sh` to wire up MangoWM keybinds, layer rules, and autostart.  
> Need the build deps first?
> ```sh
> sudo pacman -S --needed git rust base-devel libxkbcommon alsa-lib pkgconf
> ```

---

## ✨ What You Get

- **🔋 Session-only caffeine8** — Turning caffeine8 on keeps the Surface awake with the lid closed. Turning it off releases the elogind/display inhibitors and restores the existing sleep policy. Nothing is written to /etc.
- **🕒 Smart Top Pill** — Shows the live clock at rest; hover left to switch MangoWM workspaces or right for active tray icons.
- **🎛️ Control Center** — Wi-Fi, Bluetooth, Brightness, Volume, notification preview, Power actions and a linked Display Scaler.
- **🔔 Notifications & Volume/Brightness OSD** — Mirrors `org.freedesktop.Notifications` over D-Bus without replacing your daemon. Volume and brightness keys expand the pill cleanly.
- **🎵 Music, 📅 Calendar, 📋 Clipboard, 🖼️ Wallpapers & 🎨 Themes** — Built-in panels with polished one-bounce morphs and a strict 2 px spacing grid.
- **🎭 Six Styles** — `Classic` is the default. `Solid`, `Pixel`, `Paper`, `Manga` and `Orbit` draw every menu, the pill, notifications, the volume and brightness displays, voice dictation and the tray in a look of their own, in the wallpaper's colours. Switch with the *Style* button in Themes, in Dynamite Settings, or with `style:<name>` on the socket.
- **🎙️ Hold-to-Speak Dictation** — [`tools/dictation/`](tools/dictation/README.md) records while a key is held, transcribes with **Gemini Transcribe 1**, and shows the waveform inside the default pill. Long speech is chunked for reliability.
- **⚙️ Dynamite Settings** — a libadwaita app for wallpaper, the six styles, the pill, motion, the lock screen, shortcuts, dictation and services. The previews are drawn by the island itself (`dynamite-rust render`), so they show your colours. Every change saves and applies by itself; writes are atomic and keep keys the app doesn't know.
- **🖥️ Display Scaler** — a redesigned per-display scale menu with live preview and automatic 15-second revert, reachable from Control Center and the launcher.
- **✨ Polished Motion & Spacing** — interruptible spring morphs with live speed and energy controls, menu-switch-aware dwell timers and solid-black island surfaces.
- **🔒 Session Lock** — A native-resolution lock design with crisp Hyprlock clock/date text, adjustable dimming and clock size, and a real password/Howdy input field. `dynamite-rust lockscreen` and `lock` start the authenticated locker, the Power-menu Lock button uses the same path, and `dynamite-rust lock-preview` is the reversible visual test.

---

## 📦 Optional Runtime Tools

Missing tools degrade gracefully to an empty row instead of crashing:

| Feature | Required Tools |
|---|---|
| Wi-Fi & Bluetooth | `nmcli`, `iw`, `bluetoothctl`, `rfkill` |
| Volume & Brightness | `wpctl` or `pactl`, `brightnessctl` |
| Lock screen | Hyprlock with the configured Howdy PAM service, or swaylock as a password fallback. Run <code>deploy/dynamite-lock.py --check</code> before use. |
| Large JPEG wallpapers | Optional <code>/usr/bin/djpeg</code> from libjpeg-turbo for lower peak memory. A built-in decoder is available. |
| Music & Notifications | `playerctl`, `swaync-client` |
| Clipboard & Wallpapers | `cliphist`, `wl-copy`, `swaybg`, `grim`, `curl` |
| MangoWM Workspaces & Displays | `mmsg` |
| Dictation Typing | `wtype` *(or `xdotool`)* + `input` group (`uinput`) |
| Gemini dictation key | `GEMINI_API_KEY` or `~/.config/static-dictation/gemini_api_key` (0600) |
| Display Scaler | `wlr-randr`; settings are persisted in `~/.config/mango/monitor.conf` |

---

## 🛠️ Manual Build & Run

```sh
git clone https://github.com/INDAR-Beurre/dynamite-island.git
cd dynamite-island
./build.sh
./deploy/install.sh          # optional: installs keybinds, layer rules & autostart
./deploy/install-settings.sh # optional: Dynamite Settings app (needs libadwaita 1.7+)
./scripts/install-scaler.sh # optional: Display Scaler menu + launcher entry
./target/release/dynamite-rust
```

Drive any panel via `$XDG_RUNTIME_DIR/dynamite-rust.sock`:

```sh
printf 'controlcenter' | socat - UNIX-SENDTO:"$XDG_RUNTIME_DIR/dynamite-rust.sock"
```

Supported commands include `collapsed`, `controlcenter`, `music`, `calendar`, `themes`, `style:<name>` (also `style:next`), `clipboard`, `wallpaper`, `lock-preview`, `lockscreen`, `unlock`, `dictation_start`, `dictation_end` ([full contract](docs/socket-contract.md)).

---

## 📁 Copy Dotfiles (Manual Setup)

Prefer to wire up your MangoWM dotfiles by hand instead of running `./deploy/install.sh`? Copy these snippets into your `~/.config/mango/` files (replace `$HOME/.local/share/dynamite-island` if you cloned elsewhere):

### 1. Keybinds — `~/.config/mango/bind.conf`
```ini
bind=SUPER,space,spawn,/home/YOUR_USER/.local/share/dynamite-island/target/release/dynamite-rust launcher
bind=SUPER,v,spawn,/home/YOUR_USER/.local/share/dynamite-island/target/release/dynamite-rust clipboard
```

### 2. Layer Rules — `~/.config/mango/rule.conf`
```ini
layer_rule=no_blur:1,no_shadow:1,no_animation:1,layer_name:dynamite-rust
layer_rule=no_blur:1,no_shadow:1,layer_name:swaync-notification-window
```

### 3. Autostart — `~/.config/mango/autostart.sh`
```sh
~/.local/share/dynamite-island/target/release/dynamite-rust >/dev/null 2>&1 &
```

### 4. SwayNC (Optional) — `~/.config/mango/swaync/config.jsonc`
Prevent duplicate corner popups when your brightness/volume scripts use `notify-send`:
```jsonc
"notification-visibility": {
  "ignore-brightness": {
    "state": "ignored",
    "summary": "Helligkeit|Bildschirm ausgeschaltet"
  },
  "ignore-volume": {
    "state": "ignored",
    "summary": "Lautstärke|Stummgeschaltet"
  }
}
```

---

## ⚙️ Configuration

Edit `~/.config/dynamite-rust/config.conf` (`key=value`, `#` comments). Defaults are used if missing:

| Key | Default | Range | Purpose |
|---|---|---|---|
| `collapsed_width` | `76` | `40–600` | Collapsed pill width (logical px) |
| `bar_height` | `28` | `18–80` | Collapsed pill height (logical px) |
| `gap_top` | `3` | `0–200` | Gap above the pill |
| `hover_open` | `true` | `bool` | Expand on hover |
| `hover_state` | `controlcenter` | state | Panel opened on hover |
| `scroll_cycle` | `true` | `bool` | Scroll wheel cycles panels |
| `clock_24h` | `true` | `bool` | 24-hour clock (also lock time) |
| `anim_ms` | `160` | `0–1000` | Base morph time; 0 disables morphs |
| `motion_energy` | `50` | `0–100` | Spring damping/bounce balance |
| `menu_dwell_sec` | `12` | `0–120` | Clicked-menu auto-close delay; 0 disables |
| `lock_dim` | `52` | `0–88` | Lock wallpaper dimming percentage |
| `lock_clock_size` | `196` | `112–280` | Lock clock size (scaled per output) |
| `lock_show_date` | `true` | `bool` | Show the date under the lock clock |
| `lock_show_hint` | `true` | `bool` | Show the unlock prompt |
| `theme` | `—` | name | Island accent palette (`--apply-theme NAME`) |
| `style` | `classic` | name | How the island and its menus are drawn: `classic`, `solid`, `pixel`, `paper`, `manga` or `orbit`. Colours still come from the theme |
| `wallpaper` | `—` | filename | Wallpaper file for frost sampling |

> **Tip:** Make sure a wallpaper daemon like `swaybg` is running so the frosted glass has a background to sample.

---

## 🧪 Development

```sh
cargo clippy --all-targets --all-features -- -D warnings
cargo test --release
python3 scripts/stress/stress.py
```

---

## 📊 Measurement
A release build ran on the Surface in an isolated 2256×1504 Wayland session at 150% scale. Peak sampled proportional memory (PSS) was **17.0 MB** during 384 rapid menu changes under CPU load at maximum geometry, motion and dwell settings. All 51 wheel events landed in order. The slowest of 957 instrumented menu draws took 5.75 ms. Draw time excludes compositor presentation.

The full-screen preview peaked at **27.5 MB PSS** when opened from idle and **31.3 MB** when opened directly after rapid menu switching, then settled near 7.2–8.9 MB after closing. Decoding a 4096×2477 progressive JPEG from a cold cache briefly reached **57.0 MB PSS** including the temporary decoder while a menu was already open. These measurements use decimal MB. Settings and Hyprlock run separately. Actual usage depends on display size, image format, installed tools and content. There is no fixed memory cap.


---

## 📄 Licence

Fonts under `assets/fonts/` are licensed under **SIL Open Font License 1.1** (`OFL-Quicksand.txt`; Inter is likewise OFL).
