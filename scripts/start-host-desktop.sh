#!/usr/bin/env bash
# Desktop-entry wrapper: keep the terminal open so PINs and host approval requests are visible.
set +e

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || exit 1

bash "$ROOT/scripts/start-local.sh"
STATUS=$?

printf '\nMoonlight Universal host launcher exited with status %s.\n' "$STATUS"
if [[ -t 0 ]]; then
  read -r -p "Press Enter to close this window..." _
fi

exit "$STATUS"
