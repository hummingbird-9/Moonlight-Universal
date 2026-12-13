# HURL scope

This file is the authoritative allowlist for files covered by the **Hummingbird Universal Redistribution License (HURL)** in this repository. HURL applies only to the original work authored and owned by Hummingbird-9 in the files listed below. A file's presence in this repository, or the fact that it was edited by Hummingbird-9, does not by itself put that file under HURL.

See [LICENSE-HURL](LICENSE-HURL) for the full terms.

## Original Moonlight Universal code

### Connector

- `connector/Cargo.toml`
- `connector/README.md`
- `connector/src/main.rs`
- `connector/src/moonlight.rs`
- `connector/src/rendezvous.rs`
- `connector/src/tunnel.rs`

### Desktop application

- `desktop/.gitignore`
- `desktop/README.md`
- `desktop/package.json`
- `desktop/src-tauri/Cargo.toml`
- `desktop/src-tauri/build.rs`
- `desktop/src-tauri/capabilities/default.json`
- `desktop/src-tauri/icons/icon.svg`
- `desktop/src-tauri/src/main.rs`
- `desktop/src-tauri/src/display_power.rs`
- `desktop/src-tauri/tauri.conf.json`
- `desktop/ui/index.html`
- `desktop/ui/main.js`
- `desktop/ui/style.css`

### Rendezvous service and public connect page

- `rendezvous/README.md`
- `rendezvous/package.json`
- `rendezvous/public/_headers`
- `rendezvous/public/app.js`
- `rendezvous/public/favicon.svg`
- `rendezvous/public/index.html`
- `rendezvous/public/styles.css`
- `rendezvous/src/index.ts`
- `rendezvous/tsconfig.json`
- `rendezvous/wrangler.jsonc`

### Scripts and project documentation

- `docs/architecture.md`
- `scripts/build-engine-with-sunshine-fix.sh`
- `scripts/install-desktop-launcher.sh`
- `scripts/patch-moonlight-pairing.py`
- `scripts/start-host-desktop.sh`
- `scripts/start-local.sh`

### Project automation

- `.github/workflows/connector-build.yml`
- `.github/workflows/desktop-packages.yml`
- `.github/workflows/moonlight-pages.yml`
- `.github/workflows/rendezvous-ci.yml`

## Explicit exclusions

The following are **not** covered by HURL:

- The inherited Moonlight Web code and its original assets, including the existing `src/` and `web/` trees, whether or not individual files have since been modified.
- Code, assets, or portions derived from Flurry, Scramjet, Wisp, or any other external project or third-party source.
- Background images and other artwork unless separately confirmed as original Hummingbird-9 work and added to this allowlist.
- Third-party dependencies, submodules, generated files, vendored libraries, and other contributors' work.
- The root `LICENSE`, root build manifests, and other files that retain upstream or mixed-origin material.

The root `LICENSE` and the terms attached to upstream and third-party components remain in force for those components. Modified upstream files are deliberately excluded as whole files so HURL does not accidentally claim ownership of inherited code inside them. Hummingbird-9-authored additions inside those mixed-origin files are not separately classified by this file; they must be separated or specifically identified before being licensed under HURL.

The project cover image `cover.png` is not included in this allowlist pending separate confirmation of its authorship.
