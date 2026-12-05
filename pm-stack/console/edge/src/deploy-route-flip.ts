// GitHub Actions identity for the PM edge's machine-only release flip.
// This endpoint has no shared bearer secret: the caller proves that the
// exact main branch deploy workflow is running for the version this Worker
// serves, then the Durable Object persists the M1 routes in one write.
import { SECURITY } from "../../src/http.ts";
import { timed, unread } from "../../src/timed.ts";
import { M1_FRONT_DOOR_SURFACES, type RouteTier } from "./route-state.ts";

const ISSUER = "https://token.actions.githubusercontent.com";
const AUDIENCE = "pm-route-flip";
const REPOSITORY = "developing-today/code";
const REF = "refs/heads/main";
const WORKFLOW_REF = `${REPOSITORY}/.github/workflows/pm-console-edge-deploy.yml@${REF}`;
const JWKS_URL = `${ISSUER}/.well-known/jwks`;
const JWKS_TTL_MS = 5 * 60_000;
let jwksCache: { at: number; jwks: RouteFlipJwks } | null = null;

export interface RouteFlipClaims {
  repository: string;
  ref: string;
  workflow_ref: string;
  sha: string;
}

export interface RouteFlipJwks {
  keys: Array<JsonWebKey & { kid?: string }>;
}

export interface VerifyRouteFlipOptions {
  version: string | null | undefined;
  jwksSource?: () => Promise<RouteFlipJwks>;
  now?: number;
}

function decodePart(part: string): Record<string, unknown> | null {
  if (!/^[A-Za-z0-9_-]+$/.test(part)) return null;
  try {
    const raw = atob(part.replace(/-/g, "+").replace(/_/g, "/"));
    const bytes = Uint8Array.from(raw, (c) => c.charCodeAt(0));
    const value: unknown = JSON.parse(new TextDecoder().decode(bytes));
    return typeof value === "object" && value !== null && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

function decodeSignature(part: string): Uint8Array | null {
  if (!/^[A-Za-z0-9_-]+$/.test(part)) return null;
  try {
    const raw = atob(part.replace(/-/g, "+").replace(/_/g, "/"));
    return Uint8Array.from(raw, (c) => c.charCodeAt(0));
  } catch {
    return null;
  }
}

async function fetchGithubJwks(): Promise<RouteFlipJwks> {
  if (jwksCache && Date.now() - jwksCache.at < JWKS_TTL_MS) return jwksCache.jwks;
  const value: unknown = await timed(5_000, async (signal) => {
    const response = await fetch(JWKS_URL, { signal });
    if (!response.ok) {
      unread(response);
      throw new Error("GitHub OIDC signing keys are unavailable");
    }
    return response.json();
  });
  if (
    typeof value !== "object" ||
    value === null ||
    !Array.isArray((value as { keys?: unknown }).keys) ||
    !(value as { keys: unknown[] }).keys.every((key) => typeof key === "object" && key !== null && !Array.isArray(key))
  ) {
    throw new Error("GitHub OIDC signing keys are malformed");
  }
  const jwks = value as RouteFlipJwks;
  jwksCache = { at: Date.now(), jwks };
  return jwks;
}

/** Verify GitHub's signature and bind every authority claim to this release. */
export async function verifyRouteFlipToken(token: string, options: VerifyRouteFlipOptions): Promise<RouteFlipClaims> {
  const [encodedHeader, encodedClaims, encodedSignature, extra] = token.split(".");
  if (!encodedHeader || !encodedClaims || !encodedSignature || extra !== undefined) throw new Error("malformed token");
  const header = decodePart(encodedHeader);
  const claims = decodePart(encodedClaims);
  const signature = decodeSignature(encodedSignature);
  if (!header || !claims || !signature || header.alg !== "RS256" || typeof header.kid !== "string") {
    throw new Error("malformed token");
  }
  const jwks = await (options.jwksSource ?? fetchGithubJwks)();
  const jwk = jwks.keys.find((key) => key.kid === header.kid);
  if (!jwk) throw new Error("unknown signing key");
  const key = await crypto.subtle.importKey(
    "jwk",
    jwk,
    { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
    false,
    ["verify"],
  );
  const valid = await crypto.subtle.verify(
    "RSASSA-PKCS1-v1_5",
    key,
    signature as BufferSource,
    new TextEncoder().encode(`${encodedHeader}.${encodedClaims}`),
  );
  if (!valid) throw new Error("bad token signature");

  const now = Math.floor((options.now ?? Date.now()) / 1_000);
  const audience = claims.aud;
  if (
    claims.iss !== ISSUER ||
    !(audience === AUDIENCE || (Array.isArray(audience) && audience.includes(AUDIENCE))) ||
    typeof claims.exp !== "number" ||
    claims.exp <= now ||
    (typeof claims.nbf === "number" && claims.nbf > now + 60)
  ) {
    throw new Error("token is not current for this audience");
  }
  if (
    claims.repository !== REPOSITORY ||
    claims.ref !== REF ||
    claims.workflow_ref !== WORKFLOW_REF ||
    typeof claims.sha !== "string" ||
    !/^[0-9a-f]{40}$/.test(claims.sha) ||
    options.version !== claims.sha
  ) {
    throw new Error("token is not for this deployed main workflow version");
  }
  return {
    repository: REPOSITORY,
    ref: REF,
    workflow_ref: WORKFLOW_REF,
    sha: claims.sha,
  };
}

export interface RouteFlipHandlerDeps {
  publicHost: string;
  version: string | null | undefined;
  jwksSource?: () => Promise<RouteFlipJwks>;
  now?: number;
  flip: (surfaces: readonly string[], tier: RouteTier) => Promise<unknown>;
}

/** Workers.dev only. Canonical-host and unrelated requests never reach the flip. */
export async function handleDeployRouteFlip(request: Request, deps: RouteFlipHandlerDeps): Promise<Response | null> {
  const url = new URL(request.url);
  if (url.pathname !== "/internal/deploy-route-flip") return null;
  if (request.method !== "POST" || url.hostname === deps.publicHost || !url.hostname.endsWith(".workers.dev")) {
    return new Response("not found", { status: 404, headers: SECURITY });
  }
  const rawLength = request.headers.get("content-length");
  if (rawLength === null || !/^\d+$/.test(rawLength)) {
    return new Response("content length required", { status: 411, headers: SECURITY });
  }
  const contentLength = Number(rawLength);
  if (contentLength < 1 || contentLength > 1_024) {
    return new Response("request too large", { status: 413, headers: SECURITY });
  }
  const bearer = /^Bearer\s+(.+)$/i.exec(request.headers.get("authorization") ?? "")?.[1]?.trim();
  if (!bearer) return new Response("unauthorized", { status: 401, headers: SECURITY });
  try {
    const claims = await verifyRouteFlipToken(bearer, {
      version: deps.version,
      jwksSource: deps.jwksSource,
      now: deps.now,
    });
    const body: unknown = await request.json();
    if (
      typeof body !== "object" ||
      body === null ||
      (body as { sha?: unknown }).sha !== claims.sha
    ) {
      return new Response("release SHA mismatch", { status: 409, headers: SECURITY });
    }
    const routes = await deps.flip(M1_FRONT_DOOR_SURFACES, "hosted");
    return new Response(JSON.stringify({ ok: true, sha: claims.sha, routes }), {
      status: 200,
      headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...SECURITY },
    });
  } catch {
    return new Response("unauthorized", { status: 401, headers: SECURITY });
  }
}
