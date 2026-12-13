import { DurableObject } from "cloudflare:workers";

type PairingEntry = { hostId: string; expiresAt: number };
type PairingState = { code: string; expiresAt: number };
type ConnectionRecord = {
  requestId: string;
  displayName: string;
  createdAt: number;
  expiresAt: number;
  status: "pending" | "approved" | "denied" | "expired" | "cancelled";
  sessionExpiresAt: number;
  browserTokenHash: string;
};
type PublicConnection = {
  requestId: string;
  displayName: string;
  createdAt: number;
  expiresAt: number;
  status: ConnectionRecord["status"];
};

export interface Env {
  ASSETS: Fetcher;
  HOSTS: DurableObjectNamespace<HostSession>;
  DIRECTORY: DurableObjectNamespace<PairingDirectory>;
  LIMITERS: DurableObjectNamespace<ClientLimiter>;
}

const CODE_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LENGTH = 10;
const CODE_TTL_MS = 10 * 60 * 1000;
const REQUEST_TTL_MS = 2 * 60 * 1000;
const MAX_PENDING_REQUESTS = 8;
const TOKEN_BYTES = 32;
const MAX_PROXY_BODY_BYTES = 8 * 1024 * 1024;
const CONNECT_PAGE_ORIGIN = "https://hummingbird-9.github.io";
const CORS_HEADERS = {
  "Access-Control-Allow-Origin": CONNECT_PAGE_ORIGIN,
  "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type, Authorization",
  "Access-Control-Max-Age": "86400",
  "Vary": "Origin",
};
const PROXY_TIMEOUT_MS = 20_000;

type TunnelHttpRequest = {
  method: string;
  path: string;
  headers: Record<string, string>;
  bodyBase64?: string;
};
type TunnelHttpResponse = {
  status: number;
  headers: Record<string, string>;
  bodyBase64: string;
};
type PendingTunnelResponse = {
  resolve: (response: TunnelHttpResponse) => void;
  timeout: ReturnType<typeof setTimeout>;
};
type ControlResult = {
  authenticated: boolean;
  streaming: boolean;
  cloudflareUrl?: string | null;
  localUrl?: string | null;
  error?: string;
};
type PendingControlResponse = {
  resolve: (response: ControlResult) => void;
  timeout: ReturnType<typeof setTimeout>;
};

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunkSize = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunkSize));
  }
  return btoa(binary);
}

function base64ToBytes(value: string): Uint8Array | null {
  try {
    const binary = atob(value);
    const bytes = new Uint8Array(binary.length);
    for (let index = 0; index < binary.length; index++) {
      bytes[index] = binary.charCodeAt(index);
    }
    return bytes;
  } catch {
    return null;
  }
}

function cookieValue(request: Request, name: string): string | null {
  const cookieHeader = request.headers.get("Cookie");
  if (!cookieHeader) return null;
  for (const part of cookieHeader.split(";")) {
    const separator = part.indexOf("=");
    if (separator < 0) continue;
    if (part.slice(0, separator).trim() === name) {
      const value = part.slice(separator + 1).trim();
      return /^[a-f0-9]{64}$/i.test(value) ? value : null;
    }
  }
  return null;
}

function json(data: unknown, status = 200): Response {
  return Response.json(data, {
    status,
    headers: {
      "Cache-Control": "no-store",
      "X-Content-Type-Options": "nosniff",
      ...CORS_HEADERS,
    },
  });
}

function error(message: string, status: number): Response {
  return json({ error: message }, status);
}

function isUuid(value: string): boolean {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(value);
}

function randomHex(byteLength = TOKEN_BYTES): string {
  const bytes = new Uint8Array(byteLength);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function makeCode(): string {
  const bytes = new Uint8Array(CODE_LENGTH);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (byte) => CODE_ALPHABET[byte & 31]).join("");
}

async function sha256(value: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function constantTimeEqual(left: string, right: string): boolean {
  if (left.length !== right.length) return false;
  let difference = 0;
  for (let index = 0; index < left.length; index++) {
    difference |= left.charCodeAt(index) ^ right.charCodeAt(index);
  }
  return difference === 0;
}

function cleanDisplayName(value: unknown, fallback: string, maxLength: number): string {
  if (typeof value !== "string") return fallback;
  const cleaned = value.replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, maxLength);
  return cleaned || fallback;
}

function normalizeCode(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const code = value.toUpperCase().replace(/[\s-]/g, "");
  return new RegExp("^[A-HJ-NP-Z2-9]{" + CODE_LENGTH + "}$").test(code) ? code : null;
}

function bearer(request: Request): string | null {
  const value = request.headers.get("Authorization");
  if (!value) return null;
  const match = /^Bearer\s+([a-f0-9]{64})$/i.exec(value);
  return match?.[1] ?? null;
}

async function readBytes(
  request: Request,
  maximumBytes: number,
): Promise<Uint8Array | "too-large" | null> {
  const declaredLength = Number(request.headers.get("Content-Length") ?? "0");
  if (declaredLength > maximumBytes) return "too-large";

  const reader = request.body?.getReader();
  if (!reader) return null;

  const chunks: Uint8Array[] = [];
  let totalBytes = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      totalBytes += value.byteLength;
      if (totalBytes > maximumBytes) {
        await reader.cancel();
        return "too-large";
      }
      chunks.push(value);
    }
    const body = new Uint8Array(totalBytes);
    let offset = 0;
    for (const chunk of chunks) {
      body.set(chunk, offset);
      offset += chunk.byteLength;
    }
    return body;
  } catch {
    return null;
  } finally {
    reader.releaseLock();
  }
}

async function readJson<T>(request: Request): Promise<T | null> {
  const declaredLength = Number(request.headers.get("Content-Length") ?? "0");
  if (declaredLength > 4096) return null;

  const reader = request.body?.getReader();
  if (!reader) return null;

  const chunks: Uint8Array[] = [];
  let totalBytes = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      totalBytes += value.byteLength;
      if (totalBytes > 4096) {
        await reader.cancel();
        return null;
      }
      chunks.push(value);
    }
    const body = new Uint8Array(totalBytes);
    let offset = 0;
    for (const chunk of chunks) {
      body.set(chunk, offset);
      offset += chunk.byteLength;
    }
    return JSON.parse(new TextDecoder().decode(body)) as T;
  } catch {
    return null;
  } finally {
    reader.releaseLock();
  }
}

function hostStub(env: Env, hostId: string): DurableObjectStub<HostSession> {
  return env.HOSTS.get(env.HOSTS.idFromName(hostId));
}

function directoryStub(env: Env, code: string): DurableObjectStub<PairingDirectory> {
  return env.DIRECTORY.get(env.DIRECTORY.idFromName("codes-" + code.slice(0, 1)));
}

function primaryHostDirectory(env: Env): DurableObjectStub<PairingDirectory> {
  return env.DIRECTORY.get(env.DIRECTORY.idFromName("primary-host"));
}

async function allowRequest(
  env: Env,
  request: Request,
  bucket: "register" | "claim" | "status" | "host" | "login",
): Promise<boolean> {
  const ip = request.headers.get("CF-Connecting-IP") ?? "unknown";
  const ipHash = await sha256(ip);
  const limiter = env.LIMITERS.get(env.LIMITERS.idFromName("ip-" + ipHash.slice(0, 32)));
  const limits = {
    register: [3, 5 * 60 * 1000],
    claim: [12, 60 * 1000],
    status: [90, 60 * 1000],
    host: [60, 60 * 1000],
    login: [5, 5 * 60 * 1000],
  } as const;
  const [limit, windowMs] = limits[bucket];
  return limiter.consume(bucket, limit, windowMs, Date.now());
}

async function issueCode(env: Env, hostId: string): Promise<PairingState | null> {
  for (let attempt = 0; attempt < 8; attempt++) {
    const code = makeCode();
    const expiresAt = Date.now() + CODE_TTL_MS;
    const reserved = await directoryStub(env, code).reserve(code, hostId, expiresAt, Date.now());
    if (!reserved) continue;

    const host = hostStub(env, hostId);
    const previous = await host.getPairing();
    await host.setPairing(code, expiresAt);

    if (previous?.code && previous.code !== code) {
      await directoryStub(env, previous.code).remove(previous.code, hostId);
    }
    return { code, expiresAt };
  }
  return null;
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const method = request.method.toUpperCase();

    if (method === "OPTIONS") {
      if (request.headers.get("Origin") !== CONNECT_PAGE_ORIGIN) {
        return new Response(null, { status: 403 });
      }
      return new Response(null, { status: 204, headers: CORS_HEADERS });
    }

    if (method === "GET" && url.pathname === "/health") {
      return json({ ok: true, service: "moonlight-universal-rendezvous" });
    }

    if (method === "POST" && url.pathname === "/v1/hosts") {
      if (!(await allowRequest(env, request, "register"))) {
        return error("Too many host registrations. Try again later.", 429);
      }

      const body = await readJson<{ displayName?: unknown }>(request);
      const displayName = cleanDisplayName(body?.displayName, "Moonlight host", 48);

      const hostId = crypto.randomUUID();
      const hostToken = randomHex();
      const host = hostStub(env, hostId);
      await host.initialize(await sha256(hostToken), displayName);

      const pairing = await issueCode(env, hostId);
      if (!pairing) return error("Could not allocate a connection code. Please retry.", 503);

      return json(
        {
          hostId,
          hostToken,
          displayName,
          code: pairing.code,
          codeExpiresAt: pairing.expiresAt,
        },
        201,
      );
    }

    if (
      method === "POST" &&
      (url.pathname === "/v1/host/login" || url.pathname === "/v1/host/start")
    ) {
      if (!(await allowRequest(env, request, "login"))) {
        return error("Too many login attempts. Wait a few minutes and try again.", 429);
      }

      const body = await readJson<{ username?: unknown; password?: unknown }>(request);
      if (
        typeof body?.username !== "string" ||
        !body.username.trim() ||
        body.username.length > 256 ||
        typeof body.password !== "string" ||
        !body.password ||
        body.password.length > 1024
      ) {
        return error("Enter your Moonlight Web username and password.", 400);
      }

      const hostId = await primaryHostDirectory(env).getActiveHost();
      if (!hostId) {
        return error("The host app has not connected yet. Start Moonlight Universal on the host PC.", 503);
      }

      const command = url.pathname.endsWith("/start") ? "start_stream" : "check_login";
      const result = await hostStub(env, hostId).runControl(
        command,
        body.username,
        body.password,
      );
      if (result === "unavailable") {
        return error("The host app is not connected. Make sure Moonlight Universal is open on the host PC.", 503);
      }
      if (!result.authenticated) {
        const message = result.error || "That Moonlight Web login was not accepted.";
        const status = message.includes("username or password") ? 401 : 503;
        return error(message, status);
      }
      if (command === "start_stream" && !result.streaming) {
        return error(result.error || "The stream could not be started.", 502);
      }

      return json({
        authenticated: true,
        streaming: result.streaming,
        cloudflareUrl: result.cloudflareUrl ?? null,
        localUrl: result.localUrl ?? null,
      });
    }

    if (method === "POST" && url.pathname === "/v1/connections") {
      if (!(await allowRequest(env, request, "claim"))) {
        return error("Too many code attempts. Wait a minute and try again.", 429);
      }

      const body = await readJson<{ code?: unknown; displayName?: unknown }>(request);
      const code = normalizeCode(body?.code);
      if (!code) return error("Enter the 10-character connection code.", 400);

      const entry = await directoryStub(env, code).lookup(code, Date.now());
      if (!entry) return error("That code is invalid or has expired.", 404);

      const displayName = cleanDisplayName(body?.displayName, "Moonlight visitor", 40);

      const created = await hostStub(env, entry.hostId).createConnection(
        code,
        displayName,
        Date.now(),
        randomHex(),
      );

      if (created === "full") {
        return error("This host already has several pending requests. Try again shortly.", 429);
      }
      if (!created) return error("That code is no longer active. Ask the host for a new one.", 410);

      return json(
        {
          hostId: entry.hostId,
          requestId: created.requestId,
          browserToken: created.browserToken,
          status: "pending",
          expiresAt: created.expiresAt,
        },
        202,
      );
    }

    const browserConnectionMatch =
      /^\/v1\/hosts\/([0-9a-f-]{36})\/connections\/([0-9a-f-]{36})$/.exec(url.pathname);
    const browserCancelMatch =
      /^\/v1\/hosts\/([0-9a-f-]{36})\/connections\/([0-9a-f-]{36})\/cancel$/.exec(url.pathname);

    if (browserConnectionMatch && method === "GET") {
      if (!(await allowRequest(env, request, "status"))) {
        return error("Too many connection status checks. Wait a minute and retry.", 429);
      }
      const hostId = browserConnectionMatch[1];
      const requestId = browserConnectionMatch[2];
      if (!isUuid(hostId) || !isUuid(requestId)) return error("Connection not found.", 404);

      const token = bearer(request);
      if (!token) return error("Connection authentication required.", 401);

      const result = await hostStub(env, hostId).getConnectionStatus(
        requestId,
        await sha256(token),
        Date.now(),
      );
      if (!result) return error("Connection request not found.", 404);
      if (result.status === "approved") {
        const response = json(result);
        const headers = new Headers(response.headers);
        const cookieName = "mu_session_" + requestId.replace(/-/g, "");
        const prefix = `/session/${hostId}/${requestId}/proxy/`;
        const maxAge = Math.max(0, Math.floor((result.expiresAt - Date.now()) / 1000));
        const secure = url.protocol === "https:" ? "; Secure" : "";
        headers.append(
          "Set-Cookie",
          `${cookieName}=${token}; Path=${prefix}; Max-Age=${maxAge}; HttpOnly; SameSite=Strict${secure}`,
        );
        return new Response(response.body, { status: response.status, headers });
      }
      return json(result);
    }

    if (browserCancelMatch && method === "POST") {
      if (!(await allowRequest(env, request, "status"))) {
        return error("Too many connection requests. Wait a minute and retry.", 429);
      }
      const hostId = browserCancelMatch[1];
      const requestId = browserCancelMatch[2];
      if (!isUuid(hostId) || !isUuid(requestId)) return error("Connection not found.", 404);

      const token = bearer(request);
      if (!token) return error("Connection authentication required.", 401);

      const result = await hostStub(env, hostId).cancelConnection(
        requestId,
        await sha256(token),
        Date.now(),
      );
      if (result === "missing") return error("Connection request not found.", 404);
      if (result === "decided") return error("Connection request has already been decided.", 409);
      return json({ requestId, status: "cancelled" });
    }

    const hostTunnelMatch = /^\/v1\/hosts\/([0-9a-f-]{36})\/tunnel$/.exec(url.pathname);
    if (hostTunnelMatch && method === "GET") {
      if (!(await allowRequest(env, request, "host"))) {
        return error("Too many host management requests. Wait a minute and retry.", 429);
      }
      const hostId = hostTunnelMatch[1];
      if (!isUuid(hostId)) return error("Host not found.", 404);
      if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
        return error("WebSocket upgrade required.", 426);
      }
      const token = bearer(request);
      if (!token) return error("Host authentication required.", 401);
      const host = hostStub(env, hostId);
      if (!(await host.authorize(await sha256(token)))) {
        return error("Host authentication failed.", 401);
      }
      return host.fetch(request);
    }

    const hostMatch =
      /^\/v1\/hosts\/([0-9a-f-]{36})(?:\/(status|code|connections\/([0-9a-f-]{36})\/decision))?$/.exec(
        url.pathname,
      );
    if (hostMatch) {
      if (!(await allowRequest(env, request, "host"))) {
        return error("Too many host management requests. Wait a minute and retry.", 429);
      }
      const hostId = hostMatch[1];
      const action = hostMatch[2];
      if (!isUuid(hostId)) return error("Host not found.", 404);

      const token = bearer(request);
      if (!token) return error("Host authentication required.", 401);

      const host = hostStub(env, hostId);
      if (!(await host.authorize(await sha256(token)))) {
        return error("Host authentication failed.", 401);
      }

      if (method === "GET" && action === "status") {
        await primaryHostDirectory(env).setActiveHost(hostId);
        return json(await host.getHostStatus(Date.now()));
      }

      if (method === "POST" && action === "code") {
        const pairing = await issueCode(env, hostId);
        if (!pairing) return error("Could not allocate a connection code. Retry.", 503);
        return json(pairing);
      }

      if (method === "POST" && action === "connections/" + hostMatch[3] + "/decision") {
        const requestId = hostMatch[3];
        if (!isUuid(requestId)) return error("Connection request not found.", 404);
        const body = await readJson<{ approved?: unknown }>(request);
        if (typeof body?.approved !== "boolean") {
          return error("The approved field must be true or false.", 400);
        }

        const result = await host.decide(requestId, body.approved, Date.now());
        if (result === "missing") return error("Connection request not found.", 404);
        if (result === "expired") return error("Connection request has expired.", 410);
        if (result === "already-decided") {
          return error("Connection request was already decided.", 409);
        }
        return json({ requestId, status: body.approved ? "approved" : "denied" });
      }

      return error("Not found.", 404);
    }

    const proxyMatch =
      /^\/session\/([0-9a-f-]{36})\/([0-9a-f-]{36})\/proxy(?:\/(.*))?$/.exec(url.pathname);
    if (proxyMatch) {
      const hostId = proxyMatch[1];
      const requestId = proxyMatch[2];
      if (!isUuid(hostId) || !isUuid(requestId)) return error("Approved session not found.", 404);

      const cookieName = "mu_session_" + requestId.replace(/-/g, "");
      const token = cookieValue(request, cookieName);
      if (!token) return error("An approved browser session is required.", 401);

      const method = request.method.toUpperCase();
      if (!["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"].includes(method)) {
        return error("HTTP method is not allowed through the session proxy.", 405);
      }

      const relativePath = proxyMatch[3] ?? "";
      const localPathname = "/" + relativePath;
      const lowerPath = localPathname.toLowerCase();
      if (
        localPathname.startsWith("//") ||
        localPathname.includes("\\") ||
        localPathname.split("/").some((part) => part === "." || part === "..") ||
        lowerPath.includes("%2e") ||
        lowerPath.includes("%2f") ||
        lowerPath.includes("%5c")
      ) {
        return error("Invalid Moonlight Web path.", 400);
      }

      const prefix = `/session/${hostId}/${requestId}/proxy`;
      if (localPathname === "/config.js") {
        return new Response(
          `window.__CONFIG_JS__ = ${JSON.stringify({ path_prefix: prefix })};`,
          {
            headers: {
              "Content-Type": "text/javascript; charset=utf-8",
              "Cache-Control": "no-store",
              "X-Content-Type-Options": "nosniff",
            },
          },
        );
      }

      let bodyBase64: string | undefined;
      if (request.body && method !== "GET" && method !== "HEAD") {
        const body = await readBytes(request, MAX_PROXY_BODY_BYTES);
        if (body === "too-large") return error("Moonlight Web request body is too large.", 413);
        if (!body) return error("Could not read the Moonlight Web request body.", 400);
        bodyBase64 = bytesToBase64(body);
      }

      const forwardedHeaders: Record<string, string> = {};
      for (const name of ["content-type", "accept", "if-match"]) {
        const value = request.headers.get(name);
        if (value) forwardedHeaders[name] = value;
      }

      const targetPath = localPathname + url.search;
      const result = await hostStub(env, hostId).proxyHttp(
        requestId,
        await sha256(token),
        Date.now(),
        {
          method,
          path: targetPath,
          headers: forwardedHeaders,
          bodyBase64,
        },
      );

      if (!result) return error("Approved session not found or expired.", 401);
      if (result === "unavailable") {
        return error("The host connector is not connected. Check the host computer and retry.", 503);
      }

      const responseBody = base64ToBytes(result.bodyBase64);
      if (!responseBody) return error("The host returned an invalid response.", 502);

      const responseHeaders = new Headers({
        "Cache-Control": "no-store",
        "X-Content-Type-Options": "nosniff",
      });
      for (const name of [
        "content-type",
        "link",
        "location",
        "accept-post",
        "content-disposition",
      ]) {
        const value = result.headers[name];
        if (!value) continue;
        responseHeaders.set(
          name,
          name === "location" && value.startsWith("/") ? prefix + value : value,
        );
      }

      const noBody = method === "HEAD" || result.status === 204 || result.status === 304;
      const responseBuffer = new ArrayBuffer(responseBody.byteLength);
      new Uint8Array(responseBuffer).set(responseBody);
      return new Response(noBody ? null : responseBuffer, {
        status: result.status,
        headers: responseHeaders,
      });
    }

    return env.ASSETS.fetch(request);
  },
};

export class PairingDirectory extends DurableObject<Env> {
  async reserve(code: string, hostId: string, expiresAt: number, now: number): Promise<boolean> {
    const key = "code:" + code;
    const existing = await this.ctx.storage.get<PairingEntry>(key);
    if (existing && existing.expiresAt > now && existing.hostId !== hostId) return false;
    await this.ctx.storage.put(key, { hostId, expiresAt } satisfies PairingEntry);
    return true;
  }

  async lookup(code: string, now: number): Promise<PairingEntry | null> {
    const key = "code:" + code;
    const existing = await this.ctx.storage.get<PairingEntry>(key);
    if (!existing) return null;
    if (existing.expiresAt <= now) {
      await this.ctx.storage.delete(key);
      return null;
    }
    return existing;
  }

  async remove(code: string, hostId: string): Promise<void> {
    const key = "code:" + code;
    const existing = await this.ctx.storage.get<PairingEntry>(key);
    if (existing?.hostId === hostId) await this.ctx.storage.delete(key);
  }

  async setActiveHost(hostId: string): Promise<void> {
    await this.ctx.storage.put("active-host", hostId);
  }

  async getActiveHost(): Promise<string | null> {
    return (await this.ctx.storage.get<string>("active-host")) ?? null;
  }
}

export class ClientLimiter extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    ctx.blockConcurrencyWhile(async () => {
      ctx.storage.sql.exec(
        "CREATE TABLE IF NOT EXISTS rate_hits (bucket TEXT NOT NULL, hit_at INTEGER NOT NULL)",
      );
      ctx.storage.sql.exec(
        "CREATE INDEX IF NOT EXISTS rate_hits_bucket_time ON rate_hits (bucket, hit_at)",
      );
    });
  }

  async consume(bucket: string, limit: number, windowMs: number, now: number): Promise<boolean> {
    const cutoff = now - windowMs;

    // Keep the check and insert synchronous so concurrent requests cannot
    // all pass a read-before-write rate-limit check.
    this.ctx.storage.sql.exec(
      "DELETE FROM rate_hits WHERE bucket = ? AND hit_at <= ?",
      bucket,
      cutoff,
    );
    const count = this.ctx.storage.sql
      .exec<{ count: number }>("SELECT COUNT(*) AS count FROM rate_hits WHERE bucket = ?", bucket)
      .one().count;

    if (count >= limit) return false;

    this.ctx.storage.sql.exec(
      "INSERT INTO rate_hits (bucket, hit_at) VALUES (?, ?)",
      bucket,
      now,
    );
    return true;
  }
}

export class HostSession extends DurableObject<Env> {
  private pendingTunnelResponses = new Map<string, PendingTunnelResponse>();
  private pendingControlResponses = new Map<string, PendingControlResponse>();

  async fetch(request: Request): Promise<Response> {
    if (
      request.method !== "GET" ||
      request.headers.get("Upgrade")?.toLowerCase() !== "websocket"
    ) {
      return new Response("WebSocket upgrade required.", { status: 426 });
    }

    for (const socket of this.ctx.getWebSockets()) {
      if (socket.readyState === WebSocket.OPEN) {
        socket.close(1012, "Replacing the host tunnel connection.");
      }
    }

    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);
    this.ctx.acceptWebSocket(server);
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(_socket: WebSocket, message: string | ArrayBuffer): Promise<void> {
    let response: unknown;
    try {
      const text = typeof message === "string"
        ? message
        : new TextDecoder().decode(message);
      response = JSON.parse(text);
    } catch {
      return;
    }

    if (!response || typeof response !== "object") return;
    const value = response as Partial<TunnelHttpResponse> & {
      type?: unknown;
      id?: unknown;
      authenticated?: unknown;
      streaming?: unknown;
      cloudflareUrl?: unknown;
      localUrl?: unknown;
      error?: unknown;
    };

    if (value.type === "control_response" && typeof value.id === "string") {
      const pending = this.pendingControlResponses.get(value.id);
      if (!pending) return;
      if (typeof value.authenticated !== "boolean" || typeof value.streaming !== "boolean") return;
      clearTimeout(pending.timeout);
      this.pendingControlResponses.delete(value.id);
      pending.resolve({
        authenticated: value.authenticated,
        streaming: value.streaming,
        cloudflareUrl: typeof value.cloudflareUrl === "string" ? value.cloudflareUrl : null,
        localUrl: typeof value.localUrl === "string" ? value.localUrl : null,
        error: typeof value.error === "string" ? value.error : undefined,
      });
      return;
    }

    if (value.type !== "http_response" || typeof value.id !== "string") return;

    const pending = this.pendingTunnelResponses.get(value.id);
    if (!pending) return;

    const status = value.status;
    const headers = value.headers;
    const bodyBase64 = value.bodyBase64;
    if (
      typeof status !== "number" ||
      !Number.isInteger(status) ||
      status < 200 ||
      status > 599 ||
      !headers ||
      typeof headers !== "object" ||
      typeof bodyBase64 !== "string"
    ) {
      return;
    }

    clearTimeout(pending.timeout);
    this.pendingTunnelResponses.delete(value.id);
    pending.resolve({
      status,
      headers: headers as Record<string, string>,
      bodyBase64,
    });
  }

  webSocketClose(_socket: WebSocket): void {
    this.failPendingTunnelRequests("The host tunnel disconnected.");
    this.failPendingControlRequests();
  }

  webSocketError(_socket: WebSocket): void {
    this.failPendingTunnelRequests("The host tunnel encountered an error.");
    this.failPendingControlRequests();
  }

  private failPendingControlRequests(): void {
    for (const [id, pending] of this.pendingControlResponses) {
      clearTimeout(pending.timeout);
      pending.resolve({
        authenticated: false,
        streaming: false,
        error: "The host tunnel disconnected.",
      });
      this.pendingControlResponses.delete(id);
    }
  }

  async runControl(
    command: string,
    username: string,
    password: string,
  ): Promise<ControlResult | "unavailable"> {
    const socket = this.ctx.getWebSockets().find((candidate) => candidate.readyState === WebSocket.OPEN);
    if (!socket) return "unavailable";

    const id = randomHex(16);
    return new Promise((resolve) => {
      const timeout = setTimeout(() => {
        this.pendingControlResponses.delete(id);
        resolve({
          authenticated: false,
          streaming: false,
          error: "The host did not respond. Check that Moonlight Universal is still running.",
        });
      }, 45_000);

      this.pendingControlResponses.set(id, { resolve, timeout });
      try {
        socket.send(JSON.stringify({
          type: "control_request",
          id,
          command,
          username,
          password,
        }));
      } catch {
        clearTimeout(timeout);
        this.pendingControlResponses.delete(id);
        resolve({
          authenticated: false,
          streaming: false,
          error: "The host tunnel is unavailable.",
        });
      }
    });
  }

  private failPendingTunnelRequests(message: string): void {
    const response: TunnelHttpResponse = {
      status: 502,
      headers: { "content-type": "application/json" },
      bodyBase64: bytesToBase64(new TextEncoder().encode(JSON.stringify({ error: message }))),
    };
    for (const [id, pending] of this.pendingTunnelResponses) {
      clearTimeout(pending.timeout);
      pending.resolve(response);
      this.pendingTunnelResponses.delete(id);
    }
  }

  async proxyHttp(
    requestId: string,
    browserTokenHash: string,
    now: number,
    request: TunnelHttpRequest,
  ): Promise<TunnelHttpResponse | null | "unavailable"> {
    const record = await this.ctx.storage.get<ConnectionRecord>("request:" + requestId);
    if (!record || !constantTimeEqual(record.browserTokenHash, browserTokenHash)) return null;
    if (record.status !== "approved") return null;
    if (record.sessionExpiresAt <= now) {
      record.status = "expired";
      await this.ctx.storage.put("request:" + requestId, record);
      return null;
    }

    const socket = this.ctx.getWebSockets().find((candidate) => candidate.readyState === WebSocket.OPEN);
    if (!socket) return "unavailable";

    const id = randomHex(16);
    const envelope = {
      type: "http_request",
      id,
      requestId,
      method: request.method,
      path: request.path,
      headers: request.headers,
      bodyBase64: request.bodyBase64,
    };

    return new Promise((resolve) => {
      const timeout = setTimeout(() => {
        this.pendingTunnelResponses.delete(id);
        resolve({
          status: 504,
          headers: { "content-type": "application/json" },
          bodyBase64: bytesToBase64(
            new TextEncoder().encode(JSON.stringify({ error: "The host did not respond in time." })),
          ),
        });
      }, PROXY_TIMEOUT_MS);

      this.pendingTunnelResponses.set(id, { resolve, timeout });
      try {
        socket.send(JSON.stringify(envelope));
      } catch {
        clearTimeout(timeout);
        this.pendingTunnelResponses.delete(id);
        resolve({
          status: 503,
          headers: { "content-type": "application/json" },
          bodyBase64: bytesToBase64(
            new TextEncoder().encode(JSON.stringify({ error: "The host tunnel is unavailable." })),
          ),
        });
      }
    });
  }

  async initialize(tokenHash: string, displayName: string): Promise<void> {
    const existing = await this.ctx.storage.get<string>("hostTokenHash");
    if (existing) throw new Error("Host identity already initialized.");
    await this.ctx.storage.put("hostTokenHash", tokenHash);
    await this.ctx.storage.put("displayName", displayName);
  }

  async authorize(tokenHash: string): Promise<boolean> {
    const expected = await this.ctx.storage.get<string>("hostTokenHash");
    return !!expected && constantTimeEqual(expected, tokenHash);
  }

  async getPairing(): Promise<PairingState | null> {
    return (await this.ctx.storage.get<PairingState>("pairing")) ?? null;
  }

  async setPairing(code: string, expiresAt: number): Promise<void> {
    await this.ctx.storage.put("pairing", { code, expiresAt } satisfies PairingState);
  }

  async createConnection(
    code: string,
    displayName: string,
    now: number,
    browserToken: string,
  ): Promise<{ requestId: string; browserToken: string; expiresAt: number } | "full" | null> {
    const pairing = await this.getPairing();
    if (!pairing || pairing.code !== code || pairing.expiresAt <= now) return null;

    const records = await this.ctx.storage.list<ConnectionRecord>({ prefix: "request:" });
    let pendingCount = 0;
    for (const record of records.values()) {
      if (record.status !== "pending") continue;
      if (record.expiresAt <= now) {
        record.status = "expired";
        await this.ctx.storage.put("request:" + record.requestId, record);
      } else {
        pendingCount += 1;
      }
    }
    if (pendingCount >= MAX_PENDING_REQUESTS) return "full";

    const requestId = crypto.randomUUID();
    const expiresAt = now + REQUEST_TTL_MS;
    const sessionExpiresAt = now + 12 * 60 * 60 * 1000;
    const record: ConnectionRecord = {
      requestId,
      displayName,
      createdAt: now,
      expiresAt,
      sessionExpiresAt,
      status: "pending",
      browserTokenHash: await sha256(browserToken),
    };

    await this.ctx.storage.put("request:" + requestId, record);
    return { requestId, browserToken, expiresAt };
  }

  async listPending(now: number): Promise<PublicConnection[]> {
    const records = await this.ctx.storage.list<ConnectionRecord>({ prefix: "request:" });
    const pending: PublicConnection[] = [];

    for (const record of records.values()) {
      if (record.status !== "pending" && record.sessionExpiresAt <= now) {
        await this.ctx.storage.delete("request:" + record.requestId);
        continue;
      }
      if (record.status === "pending" && record.expiresAt <= now) {
        record.status = "expired";
        await this.ctx.storage.put("request:" + record.requestId, record);
      }
      if (record.status === "pending") {
        pending.push({
          requestId: record.requestId,
          displayName: record.displayName,
          createdAt: record.createdAt,
          expiresAt: record.expiresAt,
          status: record.status,
        });
      }
    }

    return pending.sort((a, b) => a.createdAt - b.createdAt);
  }

  async getHostStatus(now: number): Promise<{
    displayName: string;
    code: string | null;
    codeExpiresAt: number | null;
    pending: PublicConnection[];
  }> {
    const pairing = await this.getPairing();
    const displayName = (await this.ctx.storage.get<string>("displayName")) ?? "Moonlight host";
    const active = pairing && pairing.expiresAt > now ? pairing : null;
    return {
      displayName,
      code: active?.code ?? null,
      codeExpiresAt: active?.expiresAt ?? null,
      pending: await this.listPending(now),
    };
  }

  async decide(
    requestId: string,
    approved: boolean,
    now: number,
  ): Promise<"ok" | "missing" | "expired" | "already-decided"> {
    const record = await this.ctx.storage.get<ConnectionRecord>("request:" + requestId);
    if (!record) return "missing";
    if (record.status !== "pending") return "already-decided";
    if (record.expiresAt <= now) {
      record.status = "expired";
      await this.ctx.storage.put("request:" + requestId, record);
      return "expired";
    }
    record.status = approved ? "approved" : "denied";
    await this.ctx.storage.put("request:" + requestId, record);
    return "ok";
  }

  async getConnectionStatus(
    requestId: string,
    browserTokenHash: string,
    now: number,
  ): Promise<{
    status: ConnectionRecord["status"];
    expiresAt: number;
    sessionId?: string;
  } | null> {
    const record = await this.ctx.storage.get<ConnectionRecord>("request:" + requestId);
    if (!record || !constantTimeEqual(record.browserTokenHash, browserTokenHash)) return null;

    if (record.status === "pending" && record.expiresAt <= now) {
      record.status = "expired";
      await this.ctx.storage.put("request:" + requestId, record);
    }

    if (record.status === "approved" && record.sessionExpiresAt > now) {
      return {
        status: "approved",
        expiresAt: record.sessionExpiresAt,
        sessionId: requestId,
      };
    }

    if (record.status === "approved" && record.sessionExpiresAt <= now) {
      record.status = "expired";
      await this.ctx.storage.put("request:" + requestId, record);
    }

    return { status: record.status, expiresAt: record.expiresAt };
  }

  async cancelConnection(
    requestId: string,
    browserTokenHash: string,
    now: number,
  ): Promise<"ok" | "missing" | "decided"> {
    const record = await this.ctx.storage.get<ConnectionRecord>("request:" + requestId);
    if (!record || !constantTimeEqual(record.browserTokenHash, browserTokenHash)) return "missing";
    if (record.status !== "pending" || record.expiresAt <= now) return "decided";
    record.status = "cancelled";
    await this.ctx.storage.put("request:" + requestId, record);
    return "ok";
  }
}
