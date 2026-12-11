# Moonlight Universal Connector

The connector is the desktop host-side application for Moonlight Universal. It supervises Sunshine and the adapted Moonlight Web server as one local application.

## Supervisor milestone

The current supervisor:

- Detects an already-running Sunshine instance on its configured local HTTP port and leaves that process alone.
- Otherwise searches for Sunshine beside the connector, in a bundled `sunshine/` directory, in standard installation locations, and on `PATH`.
- Starts a discovered Sunshine process and monitors it while Moonlight Web is running.
- Starts the Moonlight Web engine bound to `127.0.0.1` only.
- Finds a packaged `static/` directory or a development `dist/` directory and synchronizes its contents into the per-user configuration directory.
- Copies the upstream `web/resources/` directory when running from a source checkout, which supplies paths such as `/resources/moonlight.svg`.
- Creates a per-user configuration directory and generates the engine configuration on first launch.
- When configured with a rendezvous URL, registers the PC once, stores its 256-bit host token in a private per-user identity file, displays a 10-character code, and polls for visitor requests.
- Creates a separate local Moonlight Web administrator identity, logs into the loopback-only Moonlight Web API, and stores the credentials in a private per-user identity file.
- Registers the local Sunshine HTTP service as a Moonlight Web host and makes that host globally visible to the restricted visitor accounts.
- Creates or enforces a `Moonlight Universal Guest` role: visitors can stream with WebRTC, but cannot add hosts or use the WebSocket transport in this first pass.
- Starts Moonlight Web's one-time Sunshine pairing flow when the host is not paired yet. The connector prints the PIN; the owner enters it in Sunshine's local web interface. Already-paired hosts are reused.
- Lets the local owner approve or deny each pending request from the connector console.
- Stops processes it started when the engine exits or the connector receives Ctrl+C. It does not stop a Sunshine process that was already running before the connector started.

This is now a **local supervisor plus approval prototype**, not the finished remote streaming connector. The shared browser join page and code/approval API are present, but the approved session is not yet bridged to Moonlight HTTP/WebSocket traffic or WebRTC media. TURN relay and user-facing installer packaging are also not implemented. Do not expose the local engine to the internet or configure router port forwarding as a workaround.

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

The final installer pipeline still needs to acquire the matching Sunshine distribution for each platform, assemble this layout, preserve third-party license notices/source obligations, and produce native installers. The connector does not silently download or install software at runtime.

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

The local web interface is available at `http://127.0.0.1:8080` by default. Use `--port` to change the local engine port, `--sunshine-port` to change Sunshine's HTTP port, or `--config-dir` to override the connector's per-user configuration directory.

To enable host registration, guest-role setup, and owner approval, configure a deployed rendezvous Worker URL:

```sh
MOONLIGHT_RENDEZVOUS_URL=https://your-worker.example cargo run --manifest-path connector/Cargo.toml -- run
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

The connector stores its configuration under the operating system's normal per-user configuration directory. Override that location with `--config-dir PATH` or `MOONLIGHT_UNIVERSAL_CONFIG_DIR`. The engine stays bound to loopback until the separate, authenticated rendezvous/relay architecture is implemented.
