/**
 * Pure planning for switching the web shell to another server (#26243).
 *
 * The non-migrating opener (#27619) previews an origin and opens a
 * separate tab. A real switch additionally re-runs identity refresh
 * against the target, reconnects the world socket, and reloads assets
 * whose hash changed, preserving local drafts. This module owns only
 * the decision: given the current origin, the entered target, and the
 * asset hashes, it returns either a refusal with a named reason or the
 * ordered steps the shell must perform. It performs no network,
 * storage, or DOM work itself, so the policy is testable without a
 * browser and a refused plan can never half-migrate a session.
 */

export type ServerSwitchRefusal =
  | "unparseable-target"
  | "credentials-in-target"
  | "query-or-fragment-in-target"
  | "insecure-target"
  | "same-server";

export type ServerSwitchStep =
  | "preserve-drafts"
  | "refresh-identity"
  | "reconnect-world-socket"
  | "reload-changed-assets";

export interface ServerSwitchPlan {
  /** Normalized target origin, e.g. `https://example.com:8443`. */
  targetOrigin: string;
  /** Steps in the order the shell must perform them. */
  steps: ServerSwitchStep[];
}

export type ServerSwitchDecision = { ok: true; plan: ServerSwitchPlan } | { ok: false; reason: ServerSwitchRefusal };

function isLoopback(hostname: string): boolean {
  return hostname === "localhost" || hostname === "127.0.0.1" || hostname === "[::1]";
}

/**
 * Decide a server switch. `currentOrigin` and `target` are origin
 * strings as entered/stored; a target may carry a trailing slash or a
 * root path, which normalize away. Anything else in the path is part
 * of neither an origin nor a switch target and is refused as
 * unparseable rather than silently dropped.
 *
 * Plain `http:` is refused except on loopback, where local development
 * servers live: switching identity and drafts to a cleartext remote
 * would expose both. Embedded credentials and query/fragment are
 * refused outright — they have no meaning in an origin and are a
 * classic place to smuggle a token past a preview.
 *
 * `reload-changed-assets` is planned only when both asset hashes are
 * known and differ; an unknown hash plans the reload too, because
 * running stale assets against a new server is the failure the hash
 * check exists to prevent.
 */
export function planServerSwitch(
  currentOrigin: string,
  target: string,
  currentAssetHash: string | null,
  targetAssetHash: string | null,
): ServerSwitchDecision {
  let url: URL;
  try {
    url = new URL(target.trim());
  } catch {
    return { ok: false, reason: "unparseable-target" };
  }
  if (url.username !== "" || url.password !== "") {
    return { ok: false, reason: "credentials-in-target" };
  }
  if (url.search !== "" || url.hash !== "") {
    return { ok: false, reason: "query-or-fragment-in-target" };
  }
  if (url.pathname !== "/" && url.pathname !== "") {
    return { ok: false, reason: "unparseable-target" };
  }
  if (url.protocol !== "https:" && !(url.protocol === "http:" && isLoopback(url.hostname))) {
    return { ok: false, reason: "insecure-target" };
  }
  const targetOrigin = url.origin;
  let current: string;
  try {
    current = new URL(currentOrigin.trim()).origin;
  } catch {
    current = currentOrigin.trim();
  }
  if (targetOrigin === current) {
    return { ok: false, reason: "same-server" };
  }
  const steps: ServerSwitchStep[] = ["preserve-drafts", "refresh-identity", "reconnect-world-socket"];
  if (currentAssetHash === null || targetAssetHash === null || currentAssetHash !== targetAssetHash) {
    steps.push("reload-changed-assets");
  }
  return { ok: true, plan: { targetOrigin, steps } };
}

/** Shell effects for each planned step, keyed by step (#26243). */
export type ServerSwitchHooks = Partial<
  Record<ServerSwitchStep, (targetOrigin: string) => Promise<void> | void>
>;

export type ServerSwitchOutcome =
  | { ok: true; completed: ServerSwitchStep[] }
  | { ok: false; failedStep: ServerSwitchStep; completed: ServerSwitchStep[]; error: unknown };

/**
 * Execute a planned switch in order (#26243). Fail-closed: if any planned
 * step has no hook, nothing runs — a half-wired shell must not preserve
 * drafts and then discover it cannot refresh identity. A hook that throws
 * or rejects stops the switch at that step; later steps never run, and the
 * outcome names the failed step plus those already completed so the shell
 * can report (and, where possible, undo) an honest partial state instead
 * of claiming the session moved.
 */
export async function executeServerSwitch(
  plan: ServerSwitchPlan,
  hooks: ServerSwitchHooks,
): Promise<ServerSwitchOutcome> {
  const missing = plan.steps.find((step) => hooks[step] === undefined);
  if (missing !== undefined) {
    return {
      ok: false,
      failedStep: missing,
      completed: [],
      error: new Error(`no hook registered for server-switch step: ${missing}`),
    };
  }
  const completed: ServerSwitchStep[] = [];
  for (const step of plan.steps) {
    try {
      await hooks[step]?.(plan.targetOrigin);
    } catch (error) {
      return { ok: false, failedStep: step, completed, error };
    }
    completed.push(step);
  }
  return { ok: true, completed };
}
