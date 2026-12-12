#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

for tool in cargo rustup node npm python3; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "error: required tool '$tool' is missing." >&2
    exit 1
  }
done

NODE_MAJOR="$(node -p 'process.versions.node.split(".")[0]')"
NODE_MINOR="$(node -p 'process.versions.node.split(".")[1]')"
if (( NODE_MAJOR != 26 || NODE_MINOR < 4 )); then
  echo "error: Moonlight Web currently requires Node.js 26.4 or newer in the 26.x series." >&2
  node --version >&2
  exit 1
fi

NPM_MAJOR="$(npm --version | cut -d. -f1)"
NPM_MINOR="$(npm --version | cut -d. -f2)"
if (( NPM_MAJOR < 11 || (NPM_MAJOR == 11 && NPM_MINOR < 17) )); then
  echo "error: Moonlight Web requires npm 11.17 or newer." >&2
  npm --version >&2
  exit 1
fi

export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

if ! command -v wasm-bindgen >/dev/null 2>&1; then
  cargo install wasm-bindgen-cli --version 0.2.128 --locked
fi

if ! cargo tauri --version >/dev/null 2>&1; then
  cargo install tauri-cli --version "^2" --locked
fi

echo "==> Applying the Sunshine pairing compatibility patch..."
python3 scripts/patch-moonlight-pairing.py --touch

echo "==> Building Moonlight Web server..."
cargo build --release --locked --bin web-server

echo "==> Building Moonlight Web frontend..."
npm ci
npm run build

rm -rf static
mv dist static

echo "==> Staging Moonlight Web resources for the desktop app..."
RESOURCES="$ROOT/desktop/src-tauri/resources"
mkdir -p "$RESOURCES"
cp "$ROOT/target/release/web-server" "$RESOURCES/web-server"
rm -rf "$RESOURCES/static"
cp -a "$ROOT/static" "$RESOURCES/static"

echo "==> Generating the application icon set..."
cd "$ROOT/desktop"
cargo tauri icon src-tauri/icons/icon.svg --output src-tauri/icons

echo "==> Building the Linux desktop application..."
cargo tauri build --bundles appimage

echo
echo "Linux desktop build finished."
echo "Look in desktop/src-tauri/target/release/bundle/appimage/"
