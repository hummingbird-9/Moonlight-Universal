#!/usr/bin/env bash
# Launch Sunshine + Moonlight Web and publish a temporary Cloudflare Quick Tunnel.
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

HOST="127.0.0.1"
PORT="8080"
ORIGIN="http://${HOST}:${PORT}"
SERVER="$ROOT/target/release/web-server"

SUNSHINE_PID=""
SERVER_PID=""
TUNNEL_PID=""
LOG_PID=""
SUNSHINE_SERVICE_STARTED=0
TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/moonlight-share.XXXXXX")"
SUNSHINE_LOG="$TMP_DIR/sunshine.log"
SERVER_LOG="$TMP_DIR/moonlight-web.log"
TUNNEL_LOG="$TMP_DIR/cloudflared.log"

port_open() {
  (exec 3<>"/dev/tcp/127.0.0.1/$1") >/dev/null 2>&1
}

cleanup() {
  local status=$?
  trap - EXIT INT TERM

  echo
  echo "Stopping Moonlight share session..."

  if [[ -n "$LOG_PID" ]] && kill -0 "$LOG_PID" 2>/dev/null; then
    kill "$LOG_PID" 2>/dev/null || true
    wait "$LOG_PID" 2>/dev/null || true
  fi

  if [[ -n "$TUNNEL_PID" ]] && kill -0 "$TUNNEL_PID" 2>/dev/null; then
    kill "$TUNNEL_PID" 2>/dev/null || true
    wait "$TUNNEL_PID" 2>/dev/null || true
  fi

  if [[ -n "$SERVER_PID" ]] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi

  if [[ -n "$SUNSHINE_PID" ]] && kill -0 "$SUNSHINE_PID" 2>/dev/null; then
    kill "$SUNSHINE_PID" 2>/dev/null || true
    wait "$SUNSHINE_PID" 2>/dev/null || true
  fi

  if [[ "$SUNSHINE_SERVICE_STARTED" == "1" ]]; then
    systemctl --user stop sunshine.service >/dev/null 2>&1 || true
  fi

  rm -rf "$TMP_DIR"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

for command in curl cloudflared; do
  if ! command -v "$command" >/dev/null 2>&1; then
    echo "error: required command '$command' was not found." >&2
    if [[ "$command" == "cloudflared" ]]; then
      echo "Install cloudflared first; Quick Tunnels do not require signing in." >&2
      echo "See https://developers.cloudflare.com/tunnel/get-started/quick-tunnels/" >&2
    fi
    exit 1
  fi
done

if [[ ! -x "$SERVER" ]]; then
  echo "error: Moonlight Web has not been built at:" >&2
  echo "  $SERVER" >&2
  echo "Build the release web-server first (see docs/quick-tunnel-sharing.md)." >&2
  exit 1
fi

if [[ ! -d "$ROOT/static" ]]; then
  echo "error: the static/ frontend directory is missing." >&2
  echo "Build the frontend and move dist/ to static/ first." >&2
  exit 1
fi

if port_open "$PORT"; then
  echo "error: port $PORT is already in use." >&2
  echo "Stop the other web-server using port $PORT, then retry." >&2
  exit 1
fi

echo "==> Starting Sunshine..."
if ! port_open 47989; then
  if command -v systemctl >/dev/null 2>&1 && systemctl --user cat sunshine.service >/dev/null 2>&1; then
    if systemctl --user is-active --quiet sunshine.service; then
      echo "Sunshine user service is already running."
    else
      systemctl --user start sunshine.service
      SUNSHINE_SERVICE_STARTED=1
    fi
  elif command -v sunshine >/dev/null 2>&1; then
    sunshine >"$SUNSHINE_LOG" 2>&1 &
    SUNSHINE_PID=$!
  else
    echo "error: Sunshine is not listening on port 47989 and the sunshine executable was not found." >&2
    echo "Start Sunshine, then run this launcher again." >&2
    exit 1
  fi

  READY=0
  for attempt in {1..40}; do
    if port_open 47989; then
      READY=1
      break
    fi
    if [[ -n "$SUNSHINE_PID" ]] && ! kill -0 "$SUNSHINE_PID" 2>/dev/null; then
      break
    fi
    sleep 0.5
  done
  if [[ "$READY" != "1" ]]; then
    echo "error: Sunshine did not open port 47989." >&2
    [[ -s "$SUNSHINE_LOG" ]] && cat "$SUNSHINE_LOG" >&2
    exit 1
  fi
fi

echo "==> Starting Moonlight Web on $ORIGIN..."
BIND_ADDRESS="${HOST}:${PORT}" "$SERVER" >"$SERVER_LOG" 2>&1 &
SERVER_PID=$!

READY=0
for attempt in {1..60}; do
  if curl -fsS --max-time 2 "$ORIGIN/" >/dev/null 2>&1; then
    READY=1
    break
  fi
  if ! kill -0 "$SERVER_PID" 2>/dev/null; then
    break
  fi
  sleep 0.5
done
if [[ "$READY" != "1" ]]; then
  echo "error: Moonlight Web did not become ready at $ORIGIN." >&2
  [[ -s "$SERVER_LOG" ]] && cat "$SERVER_LOG" >&2
  exit 1
fi

echo "==> Creating a free temporary Cloudflare Quick Tunnel..."
cloudflared tunnel --no-autoupdate --url "$ORIGIN" >"$TUNNEL_LOG" 2>&1 &
TUNNEL_PID=$!

SHARE_URL=""
for attempt in {1..120}; do
  SHARE_URL="$(grep -Eo 'https://[[:alnum:]-]+\.trycloudflare\.com' "$TUNNEL_LOG" | tail -n 1 || true)"
  if [[ -n "$SHARE_URL" ]]; then
    break
  fi
  if ! kill -0 "$TUNNEL_PID" 2>/dev/null; then
    break
  fi
  sleep 0.5
done

if [[ -z "$SHARE_URL" ]]; then
  echo "error: Cloudflare did not provide a trycloudflare.com URL." >&2
  [[ -s "$TUNNEL_LOG" ]] && tail -n 80 "$TUNNEL_LOG" >&2
  exit 1
fi

echo
echo "============================================================"
echo " MOONLIGHT WEB IS READY"
echo
echo " Share this link:"
echo " $SHARE_URL"
echo
echo " Local address: $ORIGIN"
echo "============================================================"
echo "Anyone with the link can reach the Moonlight login page."
echo "Give visitors a separate non-admin Moonlight account; never share your admin login."
echo "The link is temporary and stops working when this launcher exits."
echo

if command -v wl-copy >/dev/null 2>&1 && printf '%s' "$SHARE_URL" | wl-copy 2>/dev/null; then
  echo "Share link copied to the clipboard."
elif command -v xclip >/dev/null 2>&1 && printf '%s' "$SHARE_URL" | xclip -selection clipboard 2>/dev/null; then
  echo "Share link copied to the clipboard."
elif command -v xsel >/dev/null 2>&1 && printf '%s' "$SHARE_URL" | xsel --clipboard --input 2>/dev/null; then
  echo "Share link copied to the clipboard."
else
  echo "Clipboard utility not found; copy the link above manually."
fi

echo
echo "Streaming note: the webpage and WebSocket signalling use the tunnel."
echo "WebRTC media may still need a direct peer connection; if a stream fails,"
echo "try Moonlight's WebSocket data transport setting."
echo
echo "Press Ctrl+C to stop the tunnel and Moonlight Web."

tail -n 0 -F "$SERVER_LOG" "$TUNNEL_LOG" &
LOG_PID=$!

wait "$TUNNEL_PID"
