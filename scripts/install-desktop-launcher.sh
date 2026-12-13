#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
HOME_APPS="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
DESKTOP_FILE="$HOME_APPS/moonlight-universal-start-host.desktop"
RUNNER="$ROOT/scripts/start-host-desktop.sh"
ICON="$ROOT/web/resources/moonlight.svg"

command -v python3 >/dev/null 2>&1 || {
  echo "error: Python 3 is required to install the desktop shortcut." >&2
  exit 1
}
[[ -f "$RUNNER" ]] || {
  echo "error: launcher script not found: $RUNNER" >&2
  exit 1
}

mkdir -p "$HOME_APPS"
python3 - "$DESKTOP_FILE" "$RUNNER" "$ICON" <<'PY'
from pathlib import Path
import sys

destination, runner, icon = map(Path, sys.argv[1:])
def desktop_quote(value: str) -> str:
    return '"' + value.replace('\\', '\\\\').replace('"', '\\"') + '"'

lines = [
    "[Desktop Entry]",
    "Version=1.0",
    "Type=Application",
    "Name=Start Host Stream",
    "GenericName=Moonlight Universal Host",
    "Comment=Start Sunshine, Rendezvous, and Moonlight Web",
    f"Exec=/bin/bash {desktop_quote(str(runner.resolve()))}",
    f"Icon={icon.resolve()}",
    "Terminal=true",
    "StartupNotify=false",
    "Categories=Network;Utility;",
]
destination.write_text("\n".join(lines) + "\n", encoding="utf-8")
destination.chmod(0o755)
print(f"Installed application-menu entry: {destination}")
PY

if command -v xdg-user-dir >/dev/null 2>&1; then
  DESKTOP_DIR="$(xdg-user-dir DESKTOP 2>/dev/null || true)"
else
  DESKTOP_DIR="$HOME/Desktop"
fi
if [[ -n "$DESKTOP_DIR" && -d "$DESKTOP_DIR" ]]; then
  cp "$DESKTOP_FILE" "$DESKTOP_DIR/Start Host Stream.desktop"
  chmod +x "$DESKTOP_DIR/Start Host Stream.desktop"
  echo "Created desktop shortcut: $DESKTOP_DIR/Start Host Stream.desktop"
fi

if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "$DESKTOP_FILE"
fi

echo
echo "You can now launch 'Start Host Stream' from your application menu."
echo "The launcher opens one terminal for startup logs, approvals, and the initial pairing PIN."
