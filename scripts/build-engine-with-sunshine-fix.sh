#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

command -v cargo >/dev/null 2>&1 || {
  echo "error: Cargo is required. Install Rust before building Moonlight Web." >&2
  exit 1
}
command -v python3 >/dev/null 2>&1 || {
  echo "error: Python 3 is required to patch the cached dependency." >&2
  exit 1
}

# Apply the compatibility fix before Cargo compiles moonlight-common.
python3 scripts/patch-moonlight-pairing.py

# Keep parallelism modest on lower-memory host machines.
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

cargo build --release --locked --manifest-path Cargo.toml --bin web-server

echo
echo "Engine build complete: $ROOT/target/release/web-server"
echo "Restart Moonlight Universal with this rebuilt executable."
