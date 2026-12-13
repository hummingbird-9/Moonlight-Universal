#!/usr/bin/env bash
# Start the full local Moonlight Universal host stack from one terminal.
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

SHARE_ARGS=()
if [[ "${1:-}" == "--share" ]]; then
  SHARE_ARGS+=(--share)
  shift
fi
if [[ "$#" -gt 0 ]]; then
  echo "error: unknown option '$1'."
  echo "Usage: bash scripts/start-local.sh [--share]" >&2
  exit 1
fi

WORKER_PID=""
SUNSHINE_PID=""
SUNSHINE_SERVICE=""
CLEANING_UP=0

port_open() {
  local port="$1"
  (exec 3<>"/dev/tcp/127.0.0.1/$port") >/dev/null 2>&1
}

worker_healthy() {
  curl -fsS --max-time 2 http://127.0.0.1:8787/health 2>/dev/null \
    | grep -q '"moonlight-universal-rendezvous"'
}

cleanup() {
  local status=$?
  (( CLEANING_UP == 1 )) && return
  CLEANING_UP=1
  trap - EXIT INT TERM

  echo
  echo "Stopping Moonlight Universal local processes..."

  if [[ -n "$WORKER_PID" ]] && kill -0 "$WORKER_PID" 2>/dev/null; then
    kill "$WORKER_PID" 2>/dev/null || true
    wait "$WORKER_PID" 2>/dev/null || true
  fi

  if [[ -n "$SUNSHINE_PID" ]] && kill -0 "$SUNSHINE_PID" 2>/dev/null; then
    kill "$SUNSHINE_PID" 2>/dev/null || true
    wait "$SUNSHINE_PID" 2>/dev/null || true
  fi

  if [[ -n "$SUNSHINE_SERVICE" ]]; then
    echo "Sunshine was started through systemd and has been left running."
  fi

  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

for command in cargo python3 curl; do
  command -v "$command" >/dev/null 2>&1 || {
    echo "error: required command '$command' was not found." >&2
    exit 1
  }
done

if [[ ! -d "$ROOT/dist" ]]; then
  echo "error: frontend build directory '$ROOT/dist' is missing." >&2
  echo "Build the frontend first with your project frontend build process." >&2
  exit 1
fi

echo "==> Applying Sunshine pairing compatibility fix and building Moonlight Web..."
bash "$ROOT/scripts/build-engine-with-sunshine-fix.sh"

if [[ ! -x "$ROOT/target/release/web-server" ]]; then
  echo "error: the rebuilt Moonlight Web engine was not found." >&2
  exit 1
fi

# The connector stores this identity in a private local file. Only prompt
# on the first run; subsequent starts reuse the saved administrator identity.
CONFIG_ROOT="${MOONLIGHT_UNIVERSAL_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/moonlight-universal}"
ENGINE_IDENTITY="$CONFIG_ROOT/connector/moonlight-engine.json"
if [[ ! -f "$ENGINE_IDENTITY" && -z "${MOONLIGHT_WEB_ADMIN_USERNAME:-}" ]]; then
  read -r -p "Moonlight Web admin username: " MOONLIGHT_WEB_ADMIN_USERNAME
fi
if [[ ! -f "$ENGINE_IDENTITY" && -z "${MOONLIGHT_WEB_ADMIN_PASSWORD:-}" ]]; then
  read -r -s -p "Moonlight Web admin password: " MOONLIGHT_WEB_ADMIN_PASSWORD
  printf '\n'
fi
if [[ -n "${MOONLIGHT_WEB_ADMIN_USERNAME:-}" ]]; then
  export MOONLIGHT_WEB_ADMIN_USERNAME
fi
if [[ -n "${MOONLIGHT_WEB_ADMIN_PASSWORD:-}" ]]; then
  export MOONLIGHT_WEB_ADMIN_PASSWORD
fi
RENDEZVOUS_URL="${MOONLIGHT_RENDEZVOUS_URL:-}"
RENDEZVOUS_CONFIG="$CONFIG_ROOT/connector/rendezvous-url"
if [[ -z "$RENDEZVOUS_URL" && -f "$RENDEZVOUS_CONFIG" ]]; then
  RENDEZVOUS_URL="$(<"$RENDEZVOUS_CONFIG")"
fi
while [[ "$RENDEZVOUS_URL" == */ ]]; do
  RENDEZVOUS_URL="${RENDEZVOUS_URL%/}"
done

if [[ -z "$RENDEZVOUS_URL" && "${#SHARE_ARGS[@]}" -gt 0 ]]; then
  echo "Remote start needs the public URL of your deployed Rendezvous Worker."
  read -r -p "Rendezvous Worker URL: " RENDEZVOUS_URL
  if [[ -z "$RENDEZVOUS_URL" ]]; then
    echo "error: a public Rendezvous Worker URL is required for remote start." >&2
    exit 1
  fi
  mkdir -p "$(dirname "$RENDEZVOUS_CONFIG")"
  printf '%s\n' "$RENDEZVOUS_URL" > "$RENDEZVOUS_CONFIG"
  echo "Saved the Rendezvous Worker URL in $RENDEZVOUS_CONFIG"
fi

echo "==> Starting or reusing Sunshine..."
if command -v systemctl >/dev/null 2>&1 && systemctl --user cat sunshine.service >/dev/null 2>&1; then
  if systemctl --user is-active --quiet sunshine.service; then
    echo "Restarting the Sunshine user service to clear any incomplete pairing attempt..."
    systemctl --user restart sunshine.service
  else
    echo "Starting the Sunshine user service..."
    systemctl --user start sunshine.service
  fi
  SUNSHINE_SERVICE="sunshine.service"
elif port_open 47989 && command -v sunshine >/dev/null 2>&1 \
  && command -v pgrep >/dev/null 2>&1 && command -v pkill >/dev/null 2>&1 \
  && pgrep -x sunshine >/dev/null 2>&1; then
  echo "Restarting the manually launched Sunshine process to clear stale pairing attempts..."
  pkill -TERM -x sunshine
  for attempt in {1..20}; do
    if ! port_open 47989; then
      break
    fi
    sleep 0.5
  done
  if port_open 47989; then
    echo "error: Sunshine did not release port 47989 after a graceful stop." >&2
    echo "Stop the old Sunshine process and rerun Start Host Stream." >&2
    exit 1
  fi
  echo "Launching Sunshine in the background..."
  sunshine &
  SUNSHINE_PID=$!
elif port_open 47989; then
  echo "Sunshine is already listening on 127.0.0.1:47989; reusing it because its process cannot be safely restarted."
elif command -v sunshine >/dev/null 2>&1; then
  echo "Launching Sunshine in the background..."
  sunshine &
  SUNSHINE_PID=$!
else
  echo "error: Sunshine is not running and the 'sunshine' executable was not found." >&2
  exit 1
fi

for attempt in {1..60}; do
  if port_open 47989; then
    break
  fi
  if [[ -n "$SUNSHINE_PID" ]] && ! kill -0 "$SUNSHINE_PID" 2>/dev/null; then
    echo "error: Sunshine exited during startup. Check its log." >&2
    exit 1
  fi
  sleep 1
done
if ! port_open 47989; then
  echo "error: Sunshine did not open port 47989 within 60 seconds." >&2
  exit 1
fi

if [[ -n "$RENDEZVOUS_URL" ]]; then
  echo "==> Using Moonlight Universal rendezvous: $RENDEZVOUS_URL"
  if ! curl -fsS --max-time 5 "$RENDEZVOUS_URL/health" >/dev/null; then
    echo "error: the configured Rendezvous Worker did not respond at $RENDEZVOUS_URL/health." >&2
    exit 1
  fi
else
  echo "==> Starting the local Rendezvous Worker..."
  if worker_healthy; then
    echo "A Moonlight Universal Rendezvous Worker is already responding on port 8787; reusing it."
  elif port_open 8787; then
    echo "error: port 8787 is occupied by something other than the expected Rendezvous Worker." >&2
    exit 1
  else
    (
      cd "$ROOT/rendezvous"
      if [[ -x "$ROOT/rendezvous/node_modules/.bin/wrangler" ]]; then
        exec "$ROOT/rendezvous/node_modules/.bin/wrangler" dev --local --ip 127.0.0.1 --port 8787
      elif command -v wrangler >/dev/null 2>&1; then
        exec wrangler dev --local --ip 127.0.0.1 --port 8787
      elif command -v npx >/dev/null 2>&1; then
        exec npx --yes wrangler@4 dev --local --ip 127.0.0.1 --port 8787
      else
        echo "error: Wrangler is missing; install Node.js/npm or Wrangler." >&2
        exit 1
      fi
    ) &
    WORKER_PID=$!
  
    READY=0
    for attempt in {1..45}; do
      if worker_healthy; then
        READY=1
        break
      fi
      if ! kill -0 "$WORKER_PID" 2>/dev/null; then
        echo "error: Wrangler exited before the health check succeeded." >&2
        exit 1
      fi
      sleep 1
    done
    if [[ "$READY" != "1" ]]; then
      echo "error: Rendezvous Worker did not become healthy within 45 seconds." >&2
      exit 1
    fi
  fi
  
  
  RENDEZVOUS_URL="http://localhost:8787"
fi
export MOONLIGHT_RENDEZVOUS_URL="$RENDEZVOUS_URL"

echo "==> Starting Moonlight Universal connector..."
echo "Moonlight Web admin page: http://127.0.0.1:8080"
echo "Connect page: $RENDEZVOUS_URL"
if [[ "${#SHARE_ARGS[@]}" -gt 0 ]]; then
  echo "Remote start: enabled (the host controller stays connected while this app runs)"
fi
echo "Press Ctrl+C here to stop the connector and locally launched processes."
cargo run --manifest-path "$ROOT/connector/Cargo.toml" -- \
  --engine "$ROOT/target/release/web-server" \
  --static-dir "$ROOT/dist" \
  "${SHARE_ARGS[@]}" run
