# Moonlight Universal Desktop App

Moonlight Universal is a guided desktop setup app. It starts Sunshine and the
local Moonlight Web server, walks the user through the one-time pairing step,
then creates a temporary Cloudflare link that can be opened from other
devices and networks.

## What the user does

1. Open Moonlight Universal.
2. If the app says Sunshine is not installed, click **Download Sunshine**.
   If Sunshine is already there, the app says **Sunshine is installed** and
   hides the download button.
3. Click **Open Sunshine settings** for first-time Sunshine setup. This button
   starts Sunshine automatically if it is not already running. If the browser
   shows a local certificate warning, verify the address is exactly
   `https://localhost:47990`. Create a Sunshine username and password if
   Sunshine asks for one.
4. Click **Start Sunshine + Moonlight Web**. The app starts both programs and
   opens Moonlight Web in a separate window inside the desktop app.
5. Return to the setup window and enter the Moonlight Web username and
   password. This is a separate account from the Sunshine settings account.
   On first use, these details create the first Moonlight Web administrator.
6. The app displays a four-digit code and asks for the Sunshine username and
   password created in Sunshine settings. It sends the code directly to
   Sunshine through the authenticated local API. Users do not need to open
   `localhost:47990/pin` or type the code into a browser.
7. The app waits for Sunshine to confirm the pairing. The Sunshine password is
   not saved. Once confirmed, the pairing is saved and the app opens Moonlight Web.
8. The app creates a temporary Cloudflare Quick Tunnel and shows a link with
   a Copy button. People can open that link from their own devices and
   internet connections; they do not need to be on the host's Wi-Fi or know
   the host's IP address.

The activity panel in the setup window reports what is happening. It is a
status log; users do not need to type commands or passwords into it. The
Sunshine username and password are sent only to Sunshine on the local machine
for PIN approval and are not written to the app's setup file.

The native app does not save the Moonlight Web password. The separate
Moonlight Web window uses its normal sign-in screen, so sign in there with
the same Moonlight Web account.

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
git fetch origin
git switch --track -c feature/native-desktop-linux origin/feature/native-desktop-linux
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

The app uses Sunshine's authenticated local REST API to list the pending
pairing request and submit the PIN. It obtains the pending request ID and sends
the four-digit code directly to Sunshine. The API connection does not open the
PIN page. Do not expose Sunshine's web UI or its administration port to the
public internet.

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
