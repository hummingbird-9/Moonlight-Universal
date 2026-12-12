# Share Moonlight Web with a Cloudflare Quick Tunnel

This branch adds an optional one-click launcher for sharing a local Moonlight Web
instance. It uses Cloudflare Quick Tunnels, which provide a temporary
`https://….trycloudflare.com` address without a Cloudflare account or custom
domain.

## Requirements

- A built release binary at `target/release/web-server`.
- The production frontend in `static/`.
- Sunshine installed and configured, paired with Moonlight Web, and listening on
  its default local port 47989.
- `cloudflared` installed and available on `PATH`.
- `curl`.

## Start sharing

From the repository root:

```bash
bash scripts/start-share.sh
```

The launcher starts Sunshine if it is not already running and can start it
through a systemd user service when one exists. It starts Moonlight Web bound
only to `127.0.0.1:8080`, creates a Quick Tunnel to that local origin, prints
the generated public URL, and copies it to the clipboard when `wl-copy`,
`xclip`, or `xsel` is installed.

Press Ctrl+C in the launcher terminal to stop the tunnel and Moonlight Web.
Sunshine is stopped only when this launcher started it.

## Install the desktop shortcut

```bash
bash scripts/install-share-launcher.sh
```

This installs a terminal-backed application-menu entry named **Start Host
Stream**. It displays the generated link and keeps the session running until
the terminal is closed or Ctrl+C is pressed.

## Access and streaming notes

- A Quick Tunnel does not create Moonlight accounts or grant streaming
  permissions. Each visitor must sign in to Moonlight Web with an account that
  has permission to access the host. Create a separate, non-administrator
  account for each visitor; never share the administrator account.
- Anyone who obtains the temporary URL can reach the Moonlight login page.
  Keep the URL private. For an extra edge check, recent `cloudflared` versions
  support `--allowed-mail`; this adds an email one-time-PIN gate before the
  Moonlight login page.
- Quick Tunnel URLs are temporary, change on each new tunnel, and stop working
  when the `cloudflared` process exits. Cloudflare describes Quick Tunnels as
  a testing/development feature: there is no uptime guarantee, they support up
  to 200 in-flight requests, and they do not support Server-Sent Events.
- Cloudflare Tunnel proxies HTTP and WebSocket traffic. Moonlight Web's WebRTC
  media path can still require a direct peer-to-peer connection. If the page
  loads but video does not start, try the WebSocket data transport option in
  Moonlight Web; this routes the media over the proxied WebSocket connection
  instead of relying on direct WebRTC connectivity. Actual performance depends
  on the host and network.

Quick Tunnel documentation:
https://developers.cloudflare.com/tunnel/get-started/quick-tunnels/
