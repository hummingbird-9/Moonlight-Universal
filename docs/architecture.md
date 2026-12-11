# Moonlight Universal architecture

Moonlight Universal is a separate product built around an adaptation of [moonlight-web-stream](https://github.com/MrCreativ3001/moonlight-web-stream). The existing Rust streaming server and browser streaming implementation are retained as the media engine; the Universal Connector and shared web client provide the new connection experience.

## Intended connection flow

1. The desktop connector starts the local Moonlight Web engine and keeps its management interface bound to loopback.
2. The connector opens an authenticated outbound secure connection to the rendezvous service. The home router does not need an inbound port-forwarding rule.
3. The connector registers a short-lived connection code. The code identifies a pending host session; it is not by itself permission to control the PC.
4. A browser opened at the shared web-client URL submits the code and completes the host-owner approval flow.
5. The rendezvous service exchanges signaling messages. It should not carry video or audio when a direct peer-to-peer media path is available.
6. WebRTC attempts direct connectivity using ICE/STUN. A configured TURN relay is the fallback when NAT or firewall rules prevent a direct path.

## Security requirements

- Use short-lived, rate-limited connection codes with enough entropy to prevent guessing.
- Require host-owner approval and an authenticated session before launching a stream.
- Bind the local engine to loopback by default. Never silently expose its HTTP API on a public interface.
- Use TLS for connector-to-rendezvous and browser-to-service communication.
- Keep relay credentials short-lived and scoped to one session.
- Do not store Sunshine passwords, browser session secrets, or TURN credentials in source control or logs.
- Provide a visible way to revoke a session and stop remote input.

## Current implementation status

The connector now acts as a local process supervisor: it can attach to an already-running Sunshine process or start a discovered/bundled Sunshine executable, copies the frontend assets into its per-user data directory, starts the Moonlight Web engine on loopback, and monitors/shuts down processes it owns. Native installers and per-platform Sunshine payload bundling are not yet complete.

The rendezvous Worker implements host registration, short-lived 10-character codes, rate-limited browser claims, a two-minute pending approval queue, and explicit host-side approve/deny decisions. The public browser join page submits a code and polls for the owner decision. The desktop connector can register a host, keep its 256-bit host token in a per-user private file, refresh expired codes, and prompt the local owner to approve or deny requests. Host and browser credentials are independent random tokens; only their SHA-256 hashes are stored by the Worker. This remains a control-plane prototype: it does not yet bridge Moonlight HTTP/WebSocket traffic, exchange WebRTC signaling, or relay media. The inherited local username/password API and manual Add Host flow remain active until the approved-session transport path is implemented.

No port-forwarding setup is part of the intended user experience. A TURN relay is still required for networks where peer-to-peer NAT traversal cannot succeed; that relay has bandwidth and hosting costs.
