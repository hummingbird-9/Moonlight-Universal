# Moonlight Universal Connector

The connector is the desktop host-side application for Moonlight Universal. It supervises Sunshine and the adapted Moonlight Web server as one local application.

## Supervisor milestone

The current supervisor:

- Detects an already-running Sunshine instance on its configured local HTTP port and leaves that process alone.
- Otherwise searches for Sunshine beside the connector, in a bundled `sunshine/` directory, in standard installation locations, and on `PATH`.
- Starts a discovered Sunshine process and monitors it while Moonlight Web is running.
- Starts the Moonlight Web engine on loopback by default. The desktop sharing launcher uses `--share`, which also makes the engine available to other devices on the local network.
- Finds a packaged `static/` directory or a development `dist/` directory and synchronizes its contents into the per-user configuration directory.
- Copies the upstream `web/resources/` directory when running from a source checkout, which supplies paths such as `/resources/moonlight.svg`.
- Creates a per-user configuration directory and generates the engine configuration on first launch.
- When configured with a rendezvous URL, registers the PC once and keeps an authenticated outbound connection to the Worker while the host app is running. The Worker uses this connection for remote start requests.
- Creates a separate local Moonlight Web administrator identity, logs into the loopback-only Moonlight Web API, and stores the credentials in a private per-user identity file.
- Registers the local Sunshine HTTP service as a Moonlight Web host and makes that host globally visible to the restricted visitor accounts.
- Creates or enforces a `Moonlight Universal Guest` role: visitors can stream with WebRTC, but cannot add hosts or use the WebSocket transport in this first pass.
- Starts Moonlight Web's one-time Sunshine pairing flow when the host is not paired yet. The connector prints the PIN; the owner enters it in Sunshine's local web interface. Already-paired hosts are reused.
- With `--share`, verifies the supplied Moonlight Web login on the host and starts a Cloudflare Quick Tunnel only when the user presses **Start stream** on the public connect page. It returns the Cloudflare and local network links.
- Stops processes it started when the engine exits or the connector receives Ctrl+C. It does not stop a Sunshine process that was already running before the connector started.

The public connect page is hosted by GitHub Pages at https://hummingbird-9.github.io/Moonlight-Universal/. Visitors do not need to open a Cloudflare URL or have a Cloudflare account. The deployed Rendezvous Worker runs in the background as the connection API. Sign in with an existing Moonlight Web account; the host now creates its temporary Cloudflare tunnel automatically when the host services start. The host controller must remain running, and the PC must be awake and online. The login is relayed through the Worker over HTTPS and checked by Moonlight Web on the host; the Worker does not store the credentials. The remote tunnel URL is temporary and stops working when the connector exits. The local link is only reachable on the same network. No router port forwarding is configured. WebRTC media can still depend on network connectivity; TURN relay and installer packaging remain separate work.

## Expected packaged layout

The connector's runtime discovery supports this directory layout:

```text
Moonlight Universal/
├── moonlight-universal-connector[.exe]
├── static/
│   ├── index.html
│   ├── stream.html
│   ├── admin.html
│   └── resources/
│       └── moonlight.svg
├── engine/
│   └── web-server[.exe]
└── sunshine/
    ├── sunshine[.exe]                 # Linux / Windows package layout
    ├── sunshine.AppImage              # Alternative Linux package layout
    └── Sunshine.app/                  # macOS app bundle layout
        └── Contents/MacOS/sunshine
```

The graphical desktop app packages the connector, Moonlight Web engine, static frontend, Sunshine, and the Cloudflare tunnel helper. Sunshine runs from the package's private payload and stores its configuration in Moonlight Universal's app data directory. The connector checks this bundled copy before system installations.

## Build

Requires Rust 1.100 or newer.

```sh
cargo fmt --manifest-path connector/Cargo.toml -- --check
cargo test --manifest-path connector/Cargo.toml
cargo build --manifest-path connector/Cargo.toml --release
```

## Local development

Build the Moonlight Web server:

```sh
cargo build --release
```

Build the frontend (requires the Node.js/npm versions specified by the root `package.json`):

```sh
npm ci
npm run build
```

Run the local web client without Sunshine. This mode is only for testing the web interface and supervisor; adding a host will not work unless Sunshine is installed and reachable.

```sh
cargo run --manifest-path connector/Cargo.toml -- \
  --engine ./target/release/web-server \
  --static-dir ./dist \
  --no-sunshine run
```

To test automatic Sunshine discovery or start a particular executable:

```sh
cargo run --manifest-path connector/Cargo.toml -- \
  --engine ./target/release/web-server \
  --static-dir ./dist \
  --sunshine ./sunshine/sunshine run
```

On Windows, use `web-server.exe` and `sunshine.exe` as appropriate. On macOS, place the Sunshine app bundle under `sunshine/Sunshine.app`.

The local web interface is available at `http://127.0.0.1:8080` by default. Use `--port` to change the local engine port, `--sunshine-port` to change Sunshine's HTTP port, or `--config-dir` to override the connector's per-user configuration directory. The connect page is served from the public Rendezvous Worker URL, not from the temporary stream link.

To enable the remote start controller, configure a deployed Rendezvous Worker URL and run the connector with `--share`:

```sh
MOONLIGHT_RENDEZVOUS_URL=https://your-worker.example cargo run --manifest-path connector/Cargo.toml -- --share run
```

Or pass `--rendezvous-url https://your-worker.example` directly. Use an HTTPS origin in production; plain HTTP is accepted only for localhost development.

On first run the connector creates a local Moonlight Web admin account. Its generated password and the admin identity are stored in `<config-dir>/connector/moonlight-engine.json` (mode `0600` on Unix); the password is printed once so the owner can use the local Moonlight Web UI if needed. Set `MOONLIGHT_WEB_ADMIN_USERNAME` and `MOONLIGHT_WEB_ADMIN_PASSWORD` before first launch to provide your own credentials, or set them again to override a saved connector identity when attaching to an existing Moonlight Web data directory.

The connector automatically registers Sunshine at `127.0.0.1:<sunshine-port>` in Moonlight Web. If pairing is needed, it prints a temporary PIN. Open Sunshine's local web interface, sign in, and enter that PIN; do not share it with visitors. The connector stores the Moonlight Web host ID and reuses it on later starts.

The rendezvous host identity is stored under `<config-dir>/connector/identity.json` (mode `0600` on Unix). Keep both identity files private. The connector prints a temporary code that expires after ten minutes.

When a visitor submits the code, the connector displays a numbered pending-request list with approve/deny shortcuts. Type the shown shortcut and press Enter:

```text
a 1    # approve visitor 1
d 1    # deny visitor 1
```

When there is only one pending visitor, just type `a` to approve or `d` to deny. You no longer need to copy a request ID. The older `approve <request-id-prefix>` and `deny <request-id-prefix>` forms remain supported. Use `rotate` to invalidate the displayed code and issue a replacement. The browser will report the owner decision, but it will not start a stream yet. The approved-session transport is a separate unfinished milestone.

Run diagnostics with:

```sh
cargo run --manifest-path connector/Cargo.toml -- doctor
```

The connector stores its configuration under the operating system's normal per-user configuration directory. Override that location with `--config-dir PATH` or `MOONLIGHT_UNIVERSAL_CONFIG_DIR`. Without `--share`, the engine stays bound to loopback. With `--share`, it is reachable from the local network so the page can show the LAN link.

## Remote start and host links

Deploy the `rendezvous/` Worker to your Cloudflare account. Then save its HTTPS URL in:

```sh
mkdir -p "${XDG_CONFIG_HOME:-$HOME/.config}/moonlight-universal/connector"
printf '%s\n' 'https://your-worker.example' > "${XDG_CONFIG_HOME:-$HOME/.config}/moonlight-universal/connector/rendezvous-url"
```

Replace the example URL with the Worker URL shown by your deployment. The desktop **Start Host Stream** launcher uses this saved URL and enables remote start. It starts the local Moonlight Web engine and the host controller; the Cloudflare Quick Tunnel is created automatically when the authenticated host connection comes online.

The connect page checks the username and password against the host's Moonlight Web API. Credentials pass through the HTTPS Worker connection to the host for this check and are not saved in Worker storage. A failed login cannot start a tunnel. The page does not create another Moonlight account.

The controller, Moonlight Web engine, bundled Sunshine, and Cloudflare tunnel helper must stay running on the host PC. Closing the host app or shutting down the PC makes remote start unavailable. The Cloudflare URL is temporary; it is recreated when the stream is started again. The local network URL is only for devices on the same LAN.


## Desktop application

The graphical host application lives in `desktop/`. It starts and stops the bundled connector, shows live startup logs, and opens the local Moonlight Web page or public connect page. End users should install the platform package rather than run the development shell scripts.

The Desktop packages workflow builds:
- macOS: `.dmg` for Apple Silicon and Intel
- Windows: `.exe` (NSIS) and `.msi`
- Linux: `.AppImage`, `.deb`, and `.rpm`

The package includes the Moonlight Web engine, frontend assets, connector, and HURL license notice. Sunshine remains a separate prerequisite and must be installed separately. The remote Quick Tunnel feature also requires `cloudflared` to be available on the host PC. Packages are currently unsigned; signing and macOS notarization need platform developer credentials.
