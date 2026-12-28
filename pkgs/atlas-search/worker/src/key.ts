/**
 * Query normalization and Durable Object keying (#6788).
 *
 * One DO per distinct (normalized query, effective config). The
 * key material pins everything that changes what a correct answer
 * is — ceiling, disclosure context (#12622), embedding space
 * (model revision + vector table), result depth — so a cached
 * entry can never be served across a different ceiling, context,
 * or space (the same rule the search service applies to its job
 * dedupe).
 *
 * KEY_SCHEMA 3 (#8625 slice: ceilings): the material gains the
 * per-agent ceiling. Keys change, so entries cached under v2
 * names are orphaned — never served again, retained per the
 * no-eviction policy (cache_do.ts).
 *
 * KEY_SCHEMA 4 (#16880): the material gains the corpus scope, in
 * canonical (sorted, deduplicated) form — a result computed for
 * a wider scope can never be served to a caller scoped narrower.
 * Same orphaning rule as v3.
 *
 * TENANT_KEY_SCHEMA 5 (#10166, contract #10154): a request that
 * carries a resolved cache authorization (tenant + the policy epoch
 * its authorization ran at) keys under material that also binds the
 * tenant and the policy epoch. The authorization scope is already
 * bound by the ceiling, disclosure context and corpus scope, so two
 * tenants, two scopes or two epochs can never share an entry, and a
 * raised epoch (a revocation) moves every request to fresh entries.
 * Material without an authorization is byte-identical to v4, so the
 * unthreaded path keeps its keys.
 *
 * LAUNCHPAD_KEY_SCHEMA 6 (#30921): a request that carries a
 * Launchpad user keys under material that also binds the user —
 * a page computed for one user's scope can never be served to
 * another user or to an unscoped caller. Material without a
 * Launchpad user is byte-identical to v4/v5, so the unscoped
 * paths keep their keys.
 *
 * KEY_SCHEMA 7 / TENANT_KEY_SCHEMA 8 / LAUNCHPAD_KEY_SCHEMA 9
 * (#32979): every material gains the pinned vector strategy
 * (space.ts VECTOR_BACKEND). The strategy is part of what a
 * correct answer is — an answer computed by exact scan must
 * never be served for an index-mode request or vice versa — so
 * all three shapes advance together and pre-7/8/9 entries are
 * orphaned under the usual rule.
 */
import {
  isCeiling,
  isLaunchpadUser,
  MODEL_REV,
  normalizeCorpora,
  VEC_TABLE,
  VECTOR_BACKEND,
  type Ceiling,
  type DisclosureContext,
} from "./space";

export const KEY_SCHEMA = 7;

/** Key schema for tenant-bound material (#10166). */
export const TENANT_KEY_SCHEMA = 8;

/** Key schema for Launchpad-scoped material (#30921). */
export const LAUNCHPAD_KEY_SCHEMA = 9;

/** Trim, NFC, and collapse every whitespace run to one space. */
export function normalizeQuery(q: string): string {
  return q.normalize("NFC").trim().replace(/\s+/g, " ");
}

export interface KeyParts {
  q: string;
  /** The ceiling this answer was computed under — part of the key so a
   * result can never be served to a caller with a lower ceiling. */
  ceiling: Ceiling;
  /** The resolved disclosure context the answer is bound for. */
  context: DisclosureContext;
  /** The corpus scope the answer was computed under (#16880), in
   * canonical form; empty = unscoped. Part of the key so a result
   * can never be served across scopes. */
  corpora: readonly string[];
  k: number;
  /** The tenant a cache-authorized request is bound to (#10166).
   * Given only together with `policyEpoch`. */
  tenant?: string;
  /** The policy epoch the request's authorization ran at (#10166).
   * Given only together with `tenant`. */
  policyEpoch?: number;
  /** The Launchpad user the answer is scoped to (#30921). When
   * present, the material binds the user under
   * LAUNCHPAD_KEY_SCHEMA. */
  launchpadUser?: string;
}

/** The canonical key material (field order is part of the key). */
export function keyMaterial(parts: KeyParts): string {
  if (!isCeiling(parts.ceiling)) throw new Error(`unknown ceiling ${JSON.stringify(parts.ceiling)}`);
  if (parts.launchpadUser !== undefined) {
    if (!isLaunchpadUser(parts.launchpadUser)) {
      throw new Error("launchpadUser must be a valid identity when the key binds a Launchpad user");
    }
    return JSON.stringify({
      v: LAUNCHPAD_KEY_SCHEMA,
      launchpad_user: parts.launchpadUser,
      ...(parts.tenant === undefined ? {} : { tenant: parts.tenant, policy_epoch: parts.policyEpoch }),
      q: parts.q,
      ceiling: parts.ceiling,
      context: parts.context,
      corpora: normalizeCorpora(parts.corpora),
      model_rev: MODEL_REV,
      vec_table: VEC_TABLE,
      k: parts.k,
      vector_backend: VECTOR_BACKEND,
    });
  }
  if (parts.tenant !== undefined || parts.policyEpoch !== undefined) {
    // Both halves or neither: a half-bound key could collide with
    // another tenant's or another epoch's entry.
    if (typeof parts.tenant !== "string" || parts.tenant.length === 0) {
      throw new Error("tenant must be a non-empty string when the key binds a tenant");
    }
    const epoch = parts.policyEpoch;
    if (typeof epoch !== "number" || !Number.isSafeInteger(epoch) || epoch < 0) {
      throw new Error("policyEpoch must be a non-negative integer when the key binds a tenant");
    }
    return JSON.stringify({
      v: TENANT_KEY_SCHEMA,
      tenant: parts.tenant,
      policy_epoch: epoch,
      q: parts.q,
      ceiling: parts.ceiling,
      context: parts.context,
      corpora: normalizeCorpora(parts.corpora),
      model_rev: MODEL_REV,
      vec_table: VEC_TABLE,
      k: parts.k,
      vector_backend: VECTOR_BACKEND,
    });
  }
  return JSON.stringify({
    v: KEY_SCHEMA,
    q: parts.q,
    ceiling: parts.ceiling,
    context: parts.context,
    corpora: normalizeCorpora(parts.corpora),
    model_rev: MODEL_REV,
    vec_table: VEC_TABLE,
    k: parts.k,
    vector_backend: VECTOR_BACKEND,
  });
}

export async function queryKey(parts: KeyParts): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(keyMaterial(parts)));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}
