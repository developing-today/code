// drive-door: the fleet's hosted READ door to the Google Drive
// patch-exchange folders (the @gdrive-patch-series exchange).
//
//   GET /health — unauthenticated: the Worker's version (the VERSION
//     var the versions release workflow stamps per deploy, #15793;
//     else the CF version-metadata id) and whether the Drive
//     credential is configured. Health always answers: an
//     unconfigured door is a deployed door, not a down one.
//   GET /version — unauthenticated: { ok, service, version }.
//   GET /v1/roots — authenticated (route "drive:read"): the four
//     exchange roots this door serves.
//   GET /v1/folders/<id>/children — authenticated: every non-trashed
//     child of the folder (all pages).
//   GET /v1/files/<id> — authenticated: one file's metadata.
//   GET /v1/files/<id>/content — authenticated: one file's bytes,
//     streamed through (alt=media).
//
// Two fail-closed gates stand in front of every Drive read, in this
// order: the caller gate (src/auth.ts — service tokens keyed by
// SHA-256, route "drive:read"; unconfigured answers 503, a bad or
// under-scoped token 401), then the credential gate: until the
// GOOGLE_SA_KEY_JSON secret is installed, every Drive route answers
// 503 credential_not_configured. The service account behind that
// secret holds drive.readonly scope and a Viewer share on exactly
// the four roots below — nothing broader exists to leak.
import { authorizeCaller, callerTableState } from "./auth.ts";
import { accessToken, parseServiceAccountKey, GoogleAuthError, type ServiceAccountKey } from "./google.ts";
import { downloadFile, getFile, listChildren, DriveApiError } from "./drive.ts";

export const SERVICE = "drive-door";
export const READ_ROUTE = "drive:read";

/** The four patch-exchange roots the door's service account is shared on (Viewer). */
export const ROOTS = [
  { key: "antigravity", id: "1ZNKbOdDAIMMA8cX3-NmCjXIwvJKca3Za", role: "antigravity patch exchange root" },
  { key: "code", id: "1HB89kj1YrsSzF-iGpWs7ca1xFThEk8_c", role: "code patch exchange root" },
  { key: "published", id: "1TnBd3TDVcdh_J0qW9lKs1Ge3ZwaJKPgX", role: "published patch series (under the code root)" },
  { key: "fleet", id: "1oeFOcWAizNBsEo6ZDfrJKYwb7DRi57R0", role: "fleet patch exchange root" },
] as const;

export interface Env {
  CALLER_TOKEN_SHA256?: unknown;
  GOOGLE_SA_KEY_JSON?: string;
  VERSION?: string;
  CF_VERSION_METADATA?: { id: string };
}

export function workerVersion(env: Env): string {
  return env.VERSION ?? env.CF_VERSION_METADATA?.id ?? "unknown";
}

/** The credential gate's whole test: a non-empty SA key secret is installed. */
export function credentialConfigured(env: Env): boolean {
  return typeof env.GOOGLE_SA_KEY_JSON === "string" && env.GOOGLE_SA_KEY_JSON.trim() !== "";
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

/**
 * The fail-closed caller gate shared by every /v1 route. Returns null
 * when the caller is authorized for the read route, else the error
 * response: 503 when the deployment is unconfigured or misconfigured
 * (callers not provisioned yet), 401 for a bad or under-scoped
 * credential.
 */
async function gate(env: Env, request: Request): Promise<Response | null> {
  const auth = await authorizeCaller(callerTableState(env.CALLER_TOKEN_SHA256), request.headers, READ_ROUTE);
  if (auth.ok) return null;
  if (auth.reason === "unconfigured" || auth.reason === "malformed-config") {
    return json(
      {
        error: `caller auth ${auth.reason === "malformed-config" ? "misconfigured" : "not configured"}; failing closed`,
      },
      503,
    );
  }
  return json({ error: "unauthorized" }, 401);
}

const DRIVE_ID = /^[A-Za-z0-9_-]{1,200}$/;

/** The outcome of one Drive read: a value, or the error response to serve. */
type DriveOutcome<T> = { ok: true; value: T } | { ok: false; response: Response };

/** Run one Drive read with a minted token, mapping failures to 502. */
async function withDrive<T>(
  env: Env,
  fetchFn: typeof fetch,
  run: (fetchFn: typeof fetch, token: string) => Promise<T>,
): Promise<DriveOutcome<T>> {
  let key: ServiceAccountKey;
  try {
    key = parseServiceAccountKey(env.GOOGLE_SA_KEY_JSON as string);
  } catch (e) {
    if (e instanceof GoogleAuthError)
      return { ok: false, response: json({ error: "credential_invalid", detail: e.message }, 503) };
    throw e;
  }
  try {
    const token = await accessToken(key, fetchFn);
    return { ok: true, value: await run(fetchFn, token) };
  } catch (e) {
    if (e instanceof GoogleAuthError)
      return { ok: false, response: json({ error: "google_auth_failed", stage: e.stage, detail: e.message }, 502) };
    if (e instanceof DriveApiError)
      return { ok: false, response: json({ error: "drive_api_failed", status: e.status, detail: e.message }, 502) };
    throw e;
  }
}

/** The whole fetch surface, factored out of the default export for tests. */
export async function handleFetch(request: Request, env: Env, fetchFn: typeof fetch = fetch): Promise<Response> {
  const url = new URL(request.url);
  const path = url.pathname.replace(/\/+$/, "") || "/";

  if (path === "/health" || path === "/") {
    if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
    return json({
      ok: true,
      service: SERVICE,
      version: workerVersion(env),
      credential: { configured: credentialConfigured(env) },
    });
  }
  if (path === "/version") {
    if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
    return json({ ok: true, service: SERVICE, version: workerVersion(env) });
  }

  const folderMatch = /^\/v1\/folders\/([^/]+)\/children$/.exec(path);
  const contentMatch = /^\/v1\/files\/([^/]+)\/content$/.exec(path);
  const fileMatch = /^\/v1\/files\/([^/]+)$/.exec(path);
  if (path === "/v1/roots" || folderMatch || contentMatch || fileMatch) {
    if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
    const denied = await gate(env, request);
    if (denied) return denied;
    if (!credentialConfigured(env)) return json({ error: "credential_not_configured" }, 503);

    if (path === "/v1/roots") return json({ roots: ROOTS });

    const id = decodeURIComponent((folderMatch ?? contentMatch ?? fileMatch)![1]);
    if (!DRIVE_ID.test(id)) return json({ error: "invalid Drive id" }, 400);

    if (folderMatch) {
      const out = await withDrive(env, fetchFn, (f, token) => listChildren(f, token, id));
      return out.ok ? json({ folder: id, files: out.value }) : out.response;
    }
    if (contentMatch) {
      const out = await withDrive(env, fetchFn, (f, token) => downloadFile(f, token, id));
      if (!out.ok) return out.response;
      const upstream = out.value;
      const headers = new Headers();
      headers.set("content-type", upstream.headers.get("content-type") ?? "application/octet-stream");
      const length = upstream.headers.get("content-length");
      if (length) headers.set("content-length", length);
      return new Response(upstream.body, { status: 200, headers });
    }
    const out = await withDrive(env, fetchFn, (f, token) => getFile(f, token, id));
    return out.ok ? json(out.value) : out.response;
  }

  return json({ error: "not found" }, 404);
}

export default {
  fetch(request: Request, env: Env): Promise<Response> {
    return handleFetch(request, env);
  },
};
