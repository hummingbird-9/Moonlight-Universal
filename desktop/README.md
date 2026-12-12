# Moonlight Universal Desktop App

The desktop application wraps the normal Moonlight Web interface in a native
Tauri window and automates the initial Sunshine pairing flow. Once paired, it
also creates a free Cloudflare Quick Tunnel and displays the temporary public
link for the host.

## First-run experience

1. Detect whether Sunshine is already installed.
2. Offer to install Sunshine using the operating system's package manager.
3. Start Sunshine and the local Moonlight Web server.
4. Ask for the Moonlight Web account to use. The server creates the first
   account as its administrator on first login.
5. Add this PC as `localhost`, request a pairing PIN from Moonlight Web, and
   display the PIN in the desktop app.
6. Open Sunshine's PIN page at `https://localhost:47990/pin`.
7. Wait for Sunshine to accept the PIN, save the paired state, and open
   Moonlight Web in a separate native app window.
8. Start a free Cloudflare Quick Tunnel and display its temporary
   `https://….trycloudflare.com` address.

The native app does not store the Moonlight Web password. The separate
Moonlight Web window uses its normal sign-in screen after opening.

## Linux automatic installation

The first Linux build supports:
- Arch Linux, using the official `sunshine` package from the configured
  LizardByte pacman repository. The repository must already be enabled in
  `/etc/pacman.conf`; the app does not silently change system package sources.
- Ubuntu 22.04 and 24.04, using the matching official DEB release.
- Debian 13 (Trixie), using the official Debian DEB release.
- Fedora, using the LizardByte stable COPR repository.

Package installation uses `pkexec` to display the operating system's normal
administrator approval prompt. It does not run privileged package commands
silently. Other Linux distributions should install Sunshine manually from
https://sunshine.lizardbyte.dev/ for now.

If `cloudflared` is already installed, the app reuses it. Otherwise, on Linux
it downloads Cloudflare's official architecture-matched release binary into
the app's private data directory. No Cloudflare account or custom domain is
needed for a Quick Tunnel.

## Build on Arch Linux

Install the Tauri Linux prerequisites:

```bash
sudo pacman -S --needed \
  webkit2gtk-4.1 \
  base-devel \
  curl wget file openssl \
  appmenu-gtk-module \
  libappindicator-gtk3 \
  librsvg \
  xdotool
```

Use Node.js 26.4+ (26.x), Rust 1.100.0, and npm 11.17+ as required by the
upstream Moonlight Web project. Then run:

```bash
cd ~/Moonlight-Universal
git switch feature/native-desktop-linux
bash scripts/build-desktop-linux.sh
```

The AppImage is created under:

```
desktop/src-tauri/target/release/bundle/appimage/
```

## Sunshine pairing notes

Sunshine's web UI uses a self-signed local certificate. The first time it opens,
the browser may show a certificate warning. Sunshine may also need its own
initial admin account configured before its PIN page can be used. Those are
Sunshine's own first-run steps; this app cannot bypass them.

Sunshine documents its PIN UI at `https://localhost:47990/pin`. Do not expose
Sunshine's web UI or its administration port to the public internet.

## Quick Tunnel access notes

Anyone with the temporary link can reach the Moonlight Web login page. Only
share it with people you trust, and create separate non-administrator accounts
for visitors. Do not share your Moonlight Web administrator credentials.

Quick Tunnels are temporary testing links. The address changes when the app
restarts and stops working when the app closes. Cloudflare documents a
200-in-flight-request limit and no Server-Sent Events support. If a remote
stream does not establish over WebRTC, try Moonlight Web's WebSocket data
transport setting; actual video performance depends on the network.

The app keeps Sunshine's administration page on the local machine. The public
tunnel points only to Moonlight Web at `127.0.0.1:8080`.

## Current platform scope

This first iteration builds and packages Linux. The app framework is Tauri 2,
which supports Linux, macOS, and Windows packaging. The native Sunshine
installers and tested bundles for macOS (.dmg) and Windows (.exe) are the next
platform-specific build steps; they are not included in this Linux build.
