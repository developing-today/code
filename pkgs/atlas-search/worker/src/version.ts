/**
 * The #15793 criterion-1 answer for atlas-search: the deployed commit
 * from the VERSION var (stamped per deploy at build time — see
 * cloudflare.config.ts), or "unknown" when the deploy was unstamped;
 * the edge probe records the commit only when one is named (commitOf in
 * pm-stack/console/edge/src/worker-checks.ts reads the `version` field).
 *
 * Beside the commit it reports the Cloudflare version the request was
 * served by (#18610, design #9099 §6.1): the id and tag from the
 * `CF_VERSION_METADATA` binding. A deploy without the binding still
 * answers, with `worker_version: null`; a missing or blank tag is null.
 */

/** The shape Cloudflare's version_metadata binding provides. */
export interface WorkerVersionMetadata {
  id?: unknown;
  tag?: unknown;
  timestamp?: unknown;
}

/** The Cloudflare version /version reports, or null without one. */
export interface WorkerVersion {
  id: string;
  tag: string | null;
}

export interface VersionAnswer {
  ok: true;
  service: string;
  version: string;
  worker_version: WorkerVersion | null;
}

function nonBlank(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

/** The Cloudflare version from the binding, or null when the binding is
 * absent or carries no id. */
export function workerVersion(metadata: WorkerVersionMetadata | undefined): WorkerVersion | null {
  if (typeof metadata !== "object" || metadata === null) return null;
  const id = nonBlank(metadata.id);
  if (id === null) return null;
  return { id, tag: nonBlank(metadata.tag) };
}

export function versionAnswer(env: { VERSION?: string; CF_VERSION_METADATA?: WorkerVersionMetadata }): VersionAnswer {
  const version = typeof env.VERSION === "string" ? env.VERSION.trim() : "";
  return {
    ok: true,
    service: "atlas-search",
    version: version || "unknown",
    worker_version: workerVersion(env.CF_VERSION_METADATA),
  };
}
