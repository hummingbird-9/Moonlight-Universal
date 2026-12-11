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
- Stops processes it started when the engine exits or the connector receives Ctrl+C. It does not stop a Sunshine process that was already running before the connector started.

This milestone is a **local process supervisor**, not the finished remote connector. Temporary connection codes, outbound rendezvous, host-owner approval, browser-to-host signaling, TURN relay, and user-facing installer packaging are not implemented yet. Do not expose the local engine to the internet or configure router port forwarding as a workaround.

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

Run diagnostics with:

```sh
cargo run --manifest-path connector/Cargo.toml -- doctor
```

The connector stores its configuration under the operating system's normal per-user configuration directory. Override that location with `--config-dir PATH` or `MOONLIGHT_UNIVERSAL_CONFIG_DIR`. The engine stays bound to loopback until the separate, authenticated rendezvous/relay architecture is implemented.
