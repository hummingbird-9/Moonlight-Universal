#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$ROOT/scripts/start-share.sh"
APP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
DESKTOP_FILE="$APP_DIR/moonlight-universal-start-host.desktop"

if [[ ! -x "$SCRIPT" ]]; then
  echo "error: launcher script not found or not executable: $SCRIPT" >&2
  exit 1
fi

mkdir -p "$APP_DIR"

python3 - "$SCRIPT" "$DESKTOP_FILE" <<'PY'
from pathlib import Path
import sys

script = sys.argv[1]
destination = Path(sys.argv[2])

def desktop_quote(value: str) -> str:
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"').replace("%", "%%") + '"'

content = f"""[Desktop Entry]
Version=1.0
Type=Application
Name=Start Host Stream
Comment=Start Sunshine, Moonlight Web, and a temporary share link
Exec={desktop_quote(script)}
Terminal=true
Categories=Network;Game;
"""
destination.write_text(content, encoding="utf-8")
PY

chmod 644 "$DESKTOP_FILE"
echo "Installed: $DESKTOP_FILE"
echo "Find 'Start Host Stream' in your application menu."
