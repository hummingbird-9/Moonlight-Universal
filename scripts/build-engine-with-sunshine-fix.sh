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

# The previous helper patched Cargo's Git checkout but did not force Cargo to
# discard an engine artifact that may have been compiled before the patch.
# Force the dependency sources dirty once for this patch generation, then let
# Cargo's normal fingerprints keep later launches fast.
PATCH_BUILD_MARKER="$ROOT/target/.moonlight-common-sunshine-eof-patch-v2-built"
if [[ -f "$PATCH_BUILD_MARKER" ]]; then
  python3 scripts/patch-moonlight-pairing.py
else
  echo "First build with the verified EOF fix: forcing moonlight-common to rebuild..."
  python3 scripts/patch-moonlight-pairing.py --touch
fi

# Keep parallelism modest on lower-memory host machines.
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

cargo build --release --locked --manifest-path Cargo.toml --bin web-server

mkdir -p "$ROOT/target"
touch "$PATCH_BUILD_MARKER"

echo
echo "Engine build complete: $ROOT/target/release/web-server"
echo "Sunshine EOF-delimited pairing fix is included in this build."
