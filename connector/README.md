# Moonlight Universal Connector

The connector is the desktop host-side application for Moonlight Universal. It will run on the user's PC beside Sunshine and manage the locally bundled Moonlight Web streaming engine.

## Current prototype

The first connector milestone is a small Rust supervisor that:

- Finds a matching `web-server` executable beside itself, in an `engine/` subdirectory, or at a development build path.
- Creates a per-user configuration directory.
- Generates the engine's initial configuration on first launch.
- Starts the engine bound to `127.0.0.1`, not to the public network interface.
- Keeps the engine process in the foreground so the user can stop it with Ctrl+C.

This is **not yet the complete remote connector**. Temporary connection codes, outbound rendezvous, owner approval, browser-to-host signaling, TURN relay, and installer packaging are future milestones. Do not expose the local engine to the internet or configure router port forwarding as a workaround.

## Build

Requires Rust 1.100 or newer.

```sh
cargo test --manifest-path connector/Cargo.toml
cargo build --release --manifest-path connector/Cargo.toml
```

## Run with a locally built engine

Build the root Moonlight Web server first:

```sh
cargo build --release
```

Then start the connector supervisor from the repository root:

```sh
cargo run --manifest-path connector/Cargo.toml -- --engine ./target/release/web-server run
```

On Windows, use `target/release/web-server.exe` as the engine path.

Run diagnostics with:

```sh
cargo run --manifest-path connector/Cargo.toml -- doctor
```

The connector stores its configuration under the operating system's normal per-user configuration directory. Override that location with `--config-dir PATH` or `MOONLIGHT_UNIVERSAL_CONFIG_DIR`.
