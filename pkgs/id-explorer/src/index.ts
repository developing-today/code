import { publicFeed } from "./feed-bridge.mjs";
import { path as reachPath, routeReach } from "./reach.mjs";
import { sweepPackages } from "./r2.mjs";
import { storeActor, storeResponse } from "./store.mjs";
import { starterResponse, linkStarter } from "./starter";
import { Container, getContainer } from "@cloudflare/containers";

// The `id` web interface (pkgs/id, `--features web`) running in a
// Cloudflare Container behind this Worker. The container runs its OWN
// node identity and data dir (see Dockerfile) — it is a public-network
// `id` node with a browser UI, not a window into any operator's node.
//
// Auth: Cloudflare Access is the only sign-in the visitor ever sees.
// The Access application in front of this Worker (policy: Drew only)
// authenticates the Google identity and injects a signed JWT
// (`Cf-Access-Jwt-Assertion`). This Worker verifies that JWT against
// the Access team's published certs (issuer + this app's audience +
// expiry + RS256 signature) and admits exactly the identities the
// Access policy admits: the owner's email, or an operator-issued
// Access service token (which only reaches here while a policy
// explicitly allows it — used for deployment verification, then
// removed). With identity established, the Worker presents the id
// app's own token to the container itself: the id web security layer
// accepts `Authorization: Bearer <token>` (pkgs/id
// crates/id-web/src/security.rs), so the Worker sets that header from
// its ID_WEB_TOKEN secret on every proxied request and the browser
// never handles the token — no `?token=` link, no paste step.
//
// Fail closed throughout: ID_WEB_TOKEN unset -> 503 before any
// container starts (without it the id UI would be open to anyone who
// reaches the container); Access verification unconfigured or the
// JWT missing/invalid/unauthorized -> 403, nothing proxied.
export class IdExplorerContainer extends Container {
  defaultPort = 8080;
  // An idle explorer need not burn container time; a cold start costs
  // a few seconds and the node re-joins the network on wake. NOTE: the
  // container disk is ephemeral — /data (node identity + store) does
  // not survive a restart. See README.md, "Persistence".
  sleepAfter = "10m";

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    if (env.ID_WEB_TOKEN) {
      this.envVars = { ID_WEB_TOKEN: env.ID_WEB_TOKEN };
    }
  }

  override onError(error: unknown) {
    console.log("IdExplorerContainer error:", error);
  }
}

interface Env {
  STARTER: Fetcher;
  STORE: DurableObjectNamespace;
  COMMUNITY?: DurableObjectNamespace;
  PACKAGES?: R2Bucket;
  // Optional additional Access-verified humans. Never grants workspace access.
  STORE_MEMBERS?: string;
  ID_EXPLORER: DurableObjectNamespace<IdExplorerContainer>;
  // Worker secret: `wrangler secret put ID_WEB_TOKEN` (deploy.mjs /
  // README.md). Optional in the type only so a misconfigured deploy
  // compiles — at runtime the gate below fails closed without it.
  ID_WEB_TOKEN?: string;
  // Plain var stamped per deploy (the deployed commit), read by the
  // public GET /version route (#15793 pattern). Not a secret.
  VERSION?: string;
  // Plain vars (wrangler.jsonc): the Cloudflare Access team domain
  // that issues this app's JWTs and the Access application's audience
  // tag. Public identifiers, not secrets.
  ACCESS_TEAM_DOMAIN?: string;
  ACCESS_AUD?: string;
}

// The one human identity the Access policy admits ("Drew only"). A
// verified JWT whose email is anything else is refused here even if
// a future Access policy change let it authenticate.
const ALLOWED_EMAIL = "drewrypope@gmail.com";

const json = (data: unknown, status = 200) =>
  new Response(JSON.stringify(data, null, 2), {
    status,
    headers: { "content-type": "application/json" },
  });

// --- Cloudflare Access JWT verification ----------------------------
// Platform-prescribed shape: the JWT arrives in the
// Cf-Access-Jwt-Assertion header; its signing keys are published at
// https://<team domain>/cdn-cgi/access/certs; a token is trusted only
// with a valid RS256 signature, iss == https://<team domain>, this
// app's aud, and a future exp.

interface AccessIdentity {
  // Set for a user login (the email the IdP vouched for).
  email?: string;
  subject?: string;
  // Set for an Access service token (its common name). Service tokens
  // are operator-issued and only authenticate while an Access policy
  // names them, so a verified service identity is admitted as-is.
  service?: string;
}

interface AccessJwk {
  kid?: string;
  [field: string]: unknown;
}

let jwksCache: { keys: AccessJwk[]; fetchedAt: number } | null = null;
const JWKS_TTL_MS = 10 * 60 * 1000;

function b64urlToBytes(text: string): Uint8Array {
  if (!/^[A-Za-z0-9_-]+$/.test(text)) throw new Error("invalid base64url");
  const b64 = text.replace(/-/g, "+").replace(/_/g, "/");
  const padded = b64 + "=".repeat((4 - (b64.length % 4)) % 4);
  const bin = atob(padded);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

function b64urlToJson(text: string): Record<string, unknown> {
  return JSON.parse(new TextDecoder().decode(b64urlToBytes(text)));
}

async function accessKeys(teamDomain: string): Promise<AccessJwk[]> {
  const now = Date.now();
  if (jwksCache && now - jwksCache.fetchedAt < JWKS_TTL_MS) {
    return jwksCache.keys;
  }
  const res = await fetch(`https://${teamDomain}/cdn-cgi/access/certs`, {
    redirect: "manual",
    signal: AbortSignal.timeout(8000),
  });
  if (!res.ok) throw new Error(`access certs fetch: HTTP ${res.status}`);
  const body = (await res.json()) as { keys?: AccessJwk[] };
  if (!body.keys || body.keys.length === 0) {
    throw new Error("access certs response carried no keys");
  }
  jwksCache = { keys: body.keys, fetchedAt: now };
  return body.keys;
}

// Returns the verified identity, or null for any failure (malformed,
// unknown key, bad signature, wrong issuer/audience, expired, or no
// identity claim). Callers fail closed on null.
async function verifyAccessJwt(token: string, teamDomain: string, aud: string): Promise<AccessIdentity | null> {
  const parts = token.split(".");
  if (parts.length !== 3) return null;
  const [head, payloadText, signature] = parts;
  let header: Record<string, unknown>;
  let payload: Record<string, unknown>;
  let sigBytes: Uint8Array;
  try {
    header = b64urlToJson(head);
    payload = b64urlToJson(payloadText);
    sigBytes = b64urlToBytes(signature);
  } catch {
    return null;
  }
  if (header.alg !== "RS256" || typeof header.kid !== "string") return null;

  const keys = await accessKeys(teamDomain).catch(() => null);
  if (!keys) return null;
  const jwk = keys.find((k) => k.kid === header.kid);
  if (!jwk) return null;
  const key = await crypto.subtle
    .importKey("jwk", jwk as JsonWebKey, { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" }, false, ["verify"])
    .catch(() => null);
  if (!key) return null;
  const signed = new TextEncoder().encode(`${head}.${payloadText}`);
  const ok = await crypto.subtle.verify("RSASSA-PKCS1-v1_5", key, sigBytes, signed).catch(() => false);
  if (!ok) return null;

  if (payload.iss !== `https://${teamDomain}`) return null;
  const audiences = Array.isArray(payload.aud) ? payload.aud : [payload.aud];
  if (!audiences.includes(aud)) return null;
  const nowSeconds = Math.floor(Date.now() / 1000);
  if (typeof payload.exp !== "number" || payload.exp <= nowSeconds) {
    return null;
  }

  if (typeof payload.email === "string" && payload.email !== "") {
    return {
      email: payload.email,
      subject: typeof payload.sub === "string" && payload.sub ? payload.iss + "/" + payload.sub : undefined,
    };
  }
  // Service-token JWTs carry the token's Client ID as `common_name`
  // (Cloudflare's documented claim name); `cn` is accepted as an
  // alias. Verified against a live Access-issued service-token JWT
  // on 2026-12-08: a `cn`-only check rejected it with 403.
  const serviceName = payload.common_name ?? payload.cn;
  if (typeof serviceName === "string" && serviceName !== "") {
    return { service: serviceName };
  }
  return null;
}

// A single consistent catalog. Only this Worker can address the binding.
// Construct a new request so the catalog never sees cookies or assertions.
export class Launchpad {
  constructor(
    private state: DurableObjectState,
    private env: Env,
  ) {}
  async alarm() {
    await sweepPackages(this.state.storage, this.env.PACKAGES);
  }
  async fetch(request: Request) {
    const actor = { id: request.headers.get("x-publisher"), admin: request.headers.get("x-curator") === "1" };
    return storeResponse(request, this.state.storage, actor, this.env.STARTER, this.env.PACKAGES, {
      privatePages: true,
    });
  }
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const { pathname } = new URL(request.url);

    // Plain Worker responses that touch no container, so Worker-served
    // vs container-served stays distinguishable without a token.
    if (pathname === "/worker-marker") {
      return new Response("served-by-worker\n");
    }
    if (pathname === "/version") {
      if (request.method !== "GET") {
        return json({ error: "method not allowed" }, 405);
      }
      return json({
        ok: true,
        service: "id-explorer",
        version: env.VERSION ?? "unknown",
      });
    }

    // Fail closed: no token configured means the container would serve
    // the id UI unauthenticated — refuse before any container starts.
    if (!env.ID_WEB_TOKEN) {
      return json({ error: "web token is not configured: set the ID_WEB_TOKEN Worker secret" }, 503);
    }
    // Fail closed: without the Access coordinates there is no identity
    // worth trusting, so the app stays shut rather than falling back
    // to any header a client could set itself.
    if (!env.ACCESS_TEAM_DOMAIN || !env.ACCESS_AUD) {
      return json({ error: "access verification is not configured: set ACCESS_TEAM_DOMAIN and ACCESS_AUD" }, 503);
    }

    // Cloudflare Access in front of this Worker authenticates the
    // visitor and injects the signed assertion. A request that reaches
    // here without one was not Access-authenticated — refuse it.
    const assertion = request.headers.get("cf-access-jwt-assertion");
    if (!assertion) {
      return json({ error: "cloudflare access identity required" }, 403);
    }
    const identity = await verifyAccessJwt(assertion, env.ACCESS_TEAM_DOMAIN, env.ACCESS_AUD);
    if (!identity) {
      return json({ error: "invalid cloudflare access identity" }, 403);
    }
    if (pathname === "/try/graph/api") {
      if (
        identity.email !== undefined &&
        identity.email.toLowerCase() !== ALLOWED_EMAIL &&
        !(await storeActor(identity.subject, identity.email, ALLOWED_EMAIL, env.STORE_MEMBERS))
      )
        return json({ error: "store membership required" }, 403);
      return publicFeed(request, env.COMMUNITY);
    }
    // The same origin and membership checks apply to private Explorer.
    // Only the public sector number is forwarded to the Launchpad binding.
    if (pathname === reachPath) {
      if (
        identity.email !== undefined &&
        identity.email.toLowerCase() !== ALLOWED_EMAIL &&
        !(await storeActor(identity.subject, identity.email, ALLOWED_EMAIL, env.STORE_MEMBERS))
      )
        return json({ error: "store membership required" }, 403);
      if (!env.COMMUNITY) return json({ error: "public ocean unavailable" }, 503);
      return routeReach(request, env.COMMUNITY);
    }
    if (pathname === "/try/store" || pathname.startsWith("/try/store/")) {
      const actor = await storeActor(identity.subject, identity.email, ALLOWED_EMAIL, env.STORE_MEMBERS);
      if (!actor) return json({ error: "store membership required" }, 403);
      if (pathname !== "/try/store/api") return starterResponse(request, env.STARTER);
      const headers = new Headers({
        "x-publisher": actor.id,
        "x-curator": actor.admin ? "1" : "0",
        "content-type": request.headers.get("content-type") || "",
        origin: request.headers.get("origin") || "",
      });
      const length = request.headers.get("content-length");
      if (length) headers.set("content-length", length);
      const community = new URL(request.url).searchParams.get("community") === "1";
      if (community && (!actor.admin || !env.COMMUNITY))
        return json({ error: "Public catalog administration unavailable" }, 403);
      if (community) headers.set("x-explorer-curator", actor.id);
      const binding = community ? env.COMMUNITY! : env.STORE;
      const response = await binding.get(binding.idFromName("catalog")).fetch(new Request(request, { headers }));
      if (!actor.admin || !env.COMMUNITY || request.method !== "GET") return response;
      const result = new Response(response.body, response);
      result.headers.set("X-Launchpad-Curation", "enabled");
      return result;
    }
    if (identity.email !== undefined && identity.email.toLowerCase() !== ALLOWED_EMAIL) {
      // Store members can open bundled apps, never the private container.
      if (
        (pathname === "/try" || pathname.startsWith("/try/")) &&
        (await storeActor(identity.subject, identity.email, ALLOWED_EMAIL, env.STORE_MEMBERS))
      ) {
        return starterResponse(request, env.STARTER);
      }
      return json({ error: "access identity is not authorized for this app" }, 403);
    }

    // The same identity check protects the starter. No container or
    // private storage is needed to run these apps in the browser.
    if (pathname === "/try" || pathname.startsWith("/try/")) {
      return starterResponse(request, env.STARTER);
    }

    // Identity established: the Worker itself presents the app token
    // to the container (Bearer form — the id security layer accepts
    // it on every request, WebSocket handshakes included), overwriting
    // any Authorization the client sent. The Access assertion and the
    // service-token credentials are edge-only material; strip them so
    // they never reach the app.
    const headers = new Headers(request.headers);
    headers.set("authorization", `Bearer ${env.ID_WEB_TOKEN}`);
    headers.delete("cf-access-jwt-assertion");
    headers.delete("cf-access-authenticated-user-email");
    headers.delete("cf-access-client-id");
    headers.delete("cf-access-client-secret");
    const rawCookie = headers.get("cookie");
    if (rawCookie) {
      const filtered = rawCookie
        .split(";")
        .map((c) => c.trim())
        .filter((c) => c && !/^CF_(?:Authorization|AppSession)=/i.test(c))
        .join("; ");
      if (filtered) headers.set("cookie", filtered);
      else headers.delete("cookie");
    }
    const proxied = new Request(request, { headers });

    // One singleton node behind the name "main".
    const response = await getContainer(env.ID_EXPLORER, "main").fetch(proxied);
    return linkStarter(request, response);
  },
};
