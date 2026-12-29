// Caller auth for drive-door: the fleet-hosted tenancy style
// (pkgs/fleet/hosted-worker/src/tenancy.ts, as reduced in
// pkgs/fleet/conductor-hosted/src/auth.ts) for this door's one read
// route.
//
// Callers present `Authorization: Bearer <token>`. A token is accepted
// when its SHA-256 hex digest is a key of the CALLER_TOKEN_SHA256
// table (a JSON Worker var: { "<sha256hex>": { "label": "...",
// "routes": ["drive:read"], "active": true } }) — the tenancy plane's
// service-token shape: records keyed by the token's SHA-256, scoped
// to named routes, plaintext never stored or configured here.
//
// FAIL CLOSED is the whole posture: an absent, empty, or unparseable
// table authorizes nobody; an inactive record authorizes nobody; a
// token scoped to other routes authorizes nothing here. Provisioning
// (minting a caller token and installing its hash in the var) is a
// deploy-time step; the token value itself lives in the vault by the
// name drive-door.caller-token and never in this repo.

export interface CallerRecord {
  label?: string;
  routes: string[];
  active: boolean;
}

export type CallerTable = Map<string, CallerRecord>;

export type AuthResult =
  | { ok: true; label: string | null }
  | {
      ok: false;
      reason: "unconfigured" | "malformed-config" | "no-token" | "unknown-token" | "inactive" | "route-not-granted";
    };

export type CallerTableState = { kind: "ready"; table: CallerTable } | { kind: "unconfigured" } | { kind: "malformed" };

/** Classify the CALLER_TOKEN_SHA256 var (object or JSON string). */
export function callerTableState(raw: unknown): CallerTableState {
  let value: unknown = raw;
  if (raw === undefined || raw === null) return { kind: "unconfigured" };
  if (typeof raw === "string") {
    if (raw.trim() === "") return { kind: "unconfigured" };
    try {
      value = JSON.parse(raw);
    } catch {
      return { kind: "malformed" };
    }
  }
  if (value === null || typeof value !== "object" || Array.isArray(value)) return { kind: "malformed" };
  const table: CallerTable = new Map();
  for (const [sha, rec] of Object.entries(value as Record<string, unknown>)) {
    if (!/^[0-9a-f]{64}$/.test(sha)) continue;
    if (rec === null || typeof rec !== "object" || Array.isArray(rec)) continue;
    const r = rec as { label?: unknown; routes?: unknown; active?: unknown };
    table.set(sha, {
      label: typeof r.label === "string" ? r.label : undefined,
      routes: Array.isArray(r.routes)
        ? r.routes.filter((x): x is string => typeof x === "string" && x.trim().length > 0)
        : [],
      active: r.active === undefined ? true : r.active === true,
    });
  }
  return table.size > 0 ? { kind: "ready", table } : { kind: "unconfigured" };
}

export async function sha256Hex(text: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/** Constant-time compare of two same-length hex strings. */
export function timingSafeEqual(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

/**
 * Authorize one request for one named route.
 * Oracle: every denial path above returns ok:false — there is no
 * configuration under which a request with no matching, active,
 * route-scoped record is authorized.
 */
export async function authorizeCaller(state: CallerTableState, headers: Headers, route: string): Promise<AuthResult> {
  if (state.kind !== "ready")
    return { ok: false, reason: state.kind === "malformed" ? "malformed-config" : "unconfigured" };
  const table = state.table;
  const auth = headers.get("Authorization");
  const m = auth ? /^Bearer\s+(.+)$/i.exec(auth) : null;
  const token = m ? m[1].trim() : "";
  if (!token) return { ok: false, reason: "no-token" };
  const hash = await sha256Hex(token);
  let record: CallerRecord | undefined;
  for (const [sha, rec] of table) {
    if (timingSafeEqual(sha, hash)) record = rec;
  }
  if (!record) return { ok: false, reason: "unknown-token" };
  if (!record.active) return { ok: false, reason: "inactive" };
  if (route.trim() === "" || !record.routes.includes(route)) return { ok: false, reason: "route-not-granted" };
  return { ok: true, label: record.label ?? null };
}
