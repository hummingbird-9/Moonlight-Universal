# Moonlight Universal Rendezvous

This Worker provides the first control-plane slice of the Universal connection
flow. It serves the browser code-entry page, issues short-lived host codes,
accepts visitor requests, and records an explicit owner approval or denial.

## Flow

1. The desktop connector registers a host with POST /v1/hosts. The response
   contains a host ID, a 256-bit host token, and a 10-character one-time code.
2. The connector stores the host token locally and polls
   GET /v1/hosts/{hostId}/status with an Authorization: Bearer host-token header.
3. A browser submits a code to POST /v1/connections. This creates a pending
   request and returns a separate browser token.
4. The connector displays the pending request to the PC owner. The owner must
   explicitly approve or deny it using
   POST /v1/hosts/{hostId}/connections/{requestId}/decision.
5. The browser polls GET /v1/hosts/{hostId}/connections/{requestId} with its
   browser token. After approval, that same browser token is the scoped session
   credential; it is not returned again by the service.
6. The connector currently asks the owner to approve or deny from its console
   using `approve <request-id-prefix>` or `deny <request-id-prefix>`.

## Local development

From this directory:

    npm install
    npm run typecheck
    npm run dev

Deploy with npm run deploy after authenticating Wrangler and applying the
Durable Object namespace migration in the Cloudflare account.

Open the root URL after starting Wrangler to use the browser code-entry page. To
connect a local development connector, run it with
`--rendezvous-url http://localhost:8787` and `--no-sunshine` when Sunshine is not
installed. This tests code submission and owner approval, not game streaming.

## API

- GET /health
- POST /v1/hosts — register a host; returns the host token once
- GET /v1/hosts/{hostId}/status — owner status, current code, pending requests
- POST /v1/hosts/{hostId}/code — rotate the current pairing code
- POST /v1/hosts/{hostId}/connections/{requestId}/decision — owner approval
- POST /v1/connections — browser submits a code
- GET /v1/hosts/{hostId}/connections/{requestId} — browser checks status
- POST /v1/hosts/{hostId}/connections/{requestId}/cancel — browser cancels

## Security properties in this slice

- Host tokens and browser tokens are 256-bit random values. Only SHA-256
  hashes of those tokens are stored.
- Pairing codes use a 32-character alphabet, are short-lived, and are
  rate-limited per client IP.
- Pending requests expire after two minutes. An approved browser credential is valid for up to twelve hours from request creation.
- Knowing a code only creates a pending request. It never authorizes a stream.
- The host token is never accepted in a URL or returned by status endpoints.
- The Worker does not enable cross-origin access; serve the browser UI from the
  same origin or add a narrowly scoped origin policy later.

## Deliberate limitation

This Worker currently implements registration and owner approval only. It
does not yet tunnel Moonlight HTTP requests, WebSocket control traffic, WebRTC
signaling, or media. The browser must not treat approved as a streaming
connection until that transport layer has been implemented. The existing
Moonlight account login and manual host API remain in place for now.
