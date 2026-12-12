#!/usr/bin/env bash
# Installs the GTK Display Scaler menu and its MangoWM autostart desktop entry.
set -euo pipefail
REPO="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$HOME/.local/bin/scaler"
AUTOSTART="$HOME/.config/autostart"
mkdir -p "$(dirname "$BIN")" "$AUTOSTART"
install -m 0755 "$REPO/scripts/scaler" "$BIN"
install -m 0644 "$REPO/scripts/display-scaler.desktop" "$AUTOSTART/display-scaler.desktop"
# Resolve the installed binary path in the desktop Exec line.
if command -v python3 >/dev/null 2>&1; then
  python3 - "$BIN" "$AUTOSTART/display-scaler.desktop" <<PY
import sys
bin_path, dest = sys.argv[1:]
text = open(dest).read()
text = "".join("Exec=" + bin_path + "\n" if line.startswith("Exec=") else line for line in text.splitlines(True))
open(dest, "w").write(text)
PY
fi
echo "Installed: $BIN and $AUTOSTART/display-scaler.desktop"
