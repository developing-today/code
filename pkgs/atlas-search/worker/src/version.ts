/**
 * The #15793 criterion-1 answer for atlas-search: the deployed commit
 * from the VERSION var (stamped per deploy at build time — see
 * cloudflare.config.ts), or "unknown" when the deploy was unstamped;
 * the edge probe records the commit only when one is named (commitOf in
 * pm-stack/console/edge/src/worker-checks.ts reads the `version` field).
 *
 * G4 (#18610, design #9099 §6.1): when the CF_VERSION_METADATA binding
 * is present, the answer also reports the Cloudflare version id (and
 * the version tag, when the upload carried one) beside the stamped
 * commit. Without the binding the answer is exactly the #15793 shape —
 * the route answers either way.
 */
export interface VersionAnswer {
  ok: true;
  service: string;
  version: string;
  cf_version_id?: string;
  cf_version_tag?: string;
}

export function versionAnswer(env: {
  VERSION?: string;
  CF_VERSION_METADATA?: { id?: unknown; tag?: unknown };
}): VersionAnswer {
  const version = typeof env.VERSION === "string" ? env.VERSION.trim() : "";
  const answer: VersionAnswer = { ok: true, service: "atlas-search", version: version || "unknown" };
  const metadata = env.CF_VERSION_METADATA;
  const id = typeof metadata?.id === "string" ? metadata.id.trim() : "";
  if (id) {
    answer.cf_version_id = id;
    const tag = typeof metadata?.tag === "string" ? metadata.tag.trim() : "";
    if (tag) answer.cf_version_tag = tag;
  }
  return answer;
}
