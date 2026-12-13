# Moonlight Universal Rendezvous

This Cloudflare Worker hosts the public connect page and keeps an authenticated control channel open to the host connector.

## Remote start flow

1. The host connector registers the PC and keeps an authenticated WebSocket connection to this Worker while Moonlight Universal is running.
2. A visitor opens this Worker's URL and enters an existing Moonlight Web username and password.
3. The Worker sends the login to the connected host over the control channel. The connector checks it against the local Moonlight Web API. Credentials are not written to Durable Object storage.
4. If a Cloudflare Quick Tunnel is already running, the page shows its URL and the host's local network URL.
5. If the tunnel is not running, the page offers **Start stream**. Pressing it asks the host connector to start cloudflared and return the new links.

The Worker keeps one active host per deployment. The most recently connected host becomes the active host. Keep the host PC powered on, online, and running the connector to use remote start.

The Quick Tunnel URL is temporary. It stops working when the connector exits or the tunnel is stopped. The local network URL only works from the same LAN. The connector binds Moonlight Web to the LAN only when launched in --share mode; no router port forwarding is configured.

Login requests are rate-limited. The password is forwarded over HTTPS to the host for validation and is not saved in Durable Object storage. Use a Worker deployment you control.

## Deploy

From this directory:

```sh
npm install
npm run typecheck
npx wrangler deploy
```

Use the HTTPS Worker URL printed by Wrangler as MOONLIGHT_RENDEZVOUS_URL on the host. The desktop launcher can save it in the per-user connector configuration the first time it starts.

## Local development

```sh
npm install
npm run typecheck
npm run dev
```

The local connector launcher uses http://localhost:8787 when no public Worker URL is configured. That is only for testing from the host PC; remote devices need the deployed Worker URL.

## Existing endpoints

- POST /v1/hosts — register a host
- GET /v1/hosts/{hostId}/status — authenticated host status
- GET /v1/hosts/{hostId}/tunnel — authenticated host WebSocket control channel
- POST /v1/host/login — validate a Moonlight Web login on the active host
- POST /v1/host/start — validate the login and start the Cloudflare Quick Tunnel
- POST /v1/connections — legacy code-based connection request
- GET /v1/hosts/{hostId}/connections/{requestId} — legacy request status

The legacy connection-code routes remain for compatibility, but the public page now uses the existing Moonlight Web login and remote-start flow.
