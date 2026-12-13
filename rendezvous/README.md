# Moonlight Universal Rendezvous

This Cloudflare Worker is the background rendezvous service for Moonlight Universal. Visitors do not need to open the Worker URL or have a Cloudflare account.

The public connect page is published from this repository with GitHub Pages:

**https://hummingbird-9.github.io/Moonlight-Universal/**

## Remote start flow

1. The host connector registers the PC and keeps an authenticated outbound WebSocket connection to this Worker while Moonlight Universal is running.
2. A visitor opens the GitHub Pages connect page and enters an existing Moonlight Web username and password.
3. The page sends the login request to this Worker over HTTPS. The Worker forwards it to the connected host, and the connector checks it against the local Moonlight Web API. Credentials are not written to Durable Object storage.
4. If a Quick Tunnel is already running, the page shows its remote link and the host's local network link.
5. If the tunnel is not running, the visitor can press **Start stream**. The Worker relays that request to the host connector, which starts cloudflared and returns the links.

The Worker is a background API only; the visitor-facing page is hosted by GitHub Pages. The Worker URL is embedded in the page's JavaScript as an API endpoint, not shown as the site users need to visit.

The Worker keeps one active host per deployment. The most recently connected host becomes the active host. Keep the host PC powered on, online, and running the connector to use remote start.

The Quick Tunnel URL is temporary. It stops working when the connector exits or the tunnel is stopped. The local network URL only works from the same LAN. The connector binds Moonlight Web to the LAN only when launched in --share mode; no router port forwarding is configured.

Login requests are rate-limited. The password is forwarded over HTTPS to the host for validation and is not saved in Worker storage. Use a Worker deployment you control.

## Deploy the Worker

From this directory:

```sh
npm install
npm run typecheck
npm run deploy
```

Use the HTTPS Worker URL printed by Wrangler as `MOONLIGHT_RENDEZVOUS_URL` on the host. The desktop launcher can save it in the per-user connector configuration the first time it starts. The connect page's API base URL must match the Worker deployment.

## Publish the connect page

The repository includes a GitHub Actions workflow that publishes `rendezvous/public/` to GitHub Pages whenever those files change on `main`.

Enable it once in the repository:

1. Open **Settings → Pages**.
2. Under **Build and deployment**, select **GitHub Actions** as the source.
3. Push to `main`, or manually run the **Publish Moonlight connect page** workflow.

The page is then available at https://hummingbird-9.github.io/Moonlight-Universal/. Visitors do not need a GitHub or Cloudflare account.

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

The legacy connection-code routes remain for compatibility, but the public page uses the existing Moonlight Web login and remote-start flow.
