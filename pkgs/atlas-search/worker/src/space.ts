/**
 * The pinned embedding space (developing-today/code#6788).
 *
 * The Atlas corpus lives in exactly one vector space: the pinned
 * Snowflake model at full width. These constants mirror the fleet
 * search service's own pins:
 *   - model: atlas-core `DEFAULT_MODEL`
 *     (pkgs/atlas-search/crates/atlas-core/src/types.rs)
 *   - revision: `MODEL_REV` in fleet-search `serve.rs`
 *   - table/dims: the live service config's `vec_table`
 *     (`vec_snowflake_m_v2_768_f32` — 768 dimensions, full width)
 *
 * A vector from any other space (e.g. Workers AI's 384-dim
 * bge-small) is not comparable with the corpus: cosine similarity
 * across embedding spaces is meaningless. `validateEmbed` is the
 * runtime enforcement: a miss-path embedding that does not name
 * this exact space is refused, never cached, never used.
 */
export const EMBED_MODEL = "Snowflake/snowflake-arctic-embed-m-v2.0";
export const EMBED_DIMS = 768;
export const MODEL_REV = "95c2741480856aa9666782eb4afe11959938017f";
export const VEC_TABLE = "vec_snowflake_m_v2_768_f32";

/**
 * The vector strategy this surface asks the service for (#32979):
 * `index-fill` — a shard whose discovery verified a DiskANN index
 * is served through it (approximate candidates, exact re-rank,
 * depth escalation until the pool fills); every other shard scans
 * exactly, so the strategy costs nothing until an index exists.
 * Pinned here like the model revision: it is part of what a
 * correct answer is, so it is sent on the wire (service.ts) and
 * bound into the cache key material (key.ts).
 */
export const VECTOR_BACKEND = "index-fill";

/** The one ceiling this surface may ever search under. */
export const CEILING = "personal";

/**
 * The sensitivity vocabulary (#8625 slice: ceilings), least to most
 * sensitive. The service clamps every request to the calling
 * client's cap and reports the enforced value as
 * `effective_ceiling`; the worker verifies the reported value
 * before a result may enter a Durable Object.
 */
export const CEILINGS = ["shareable", "personal", "local-only", "secret-bearing"] as const;
export type Ceiling = (typeof CEILINGS)[number];

/**
 * The canonical ladder name for each ceiling rung (#13506 stage 4:
 * public < internal < private < sensitive). The search service
 * reports `effective_ceiling` under these names from the
 * effective-ceiling output slice on; an older service reports the
 * legacy name. Requests and cache-key material keep the legacy
 * names above.
 */
export const CANONICAL_CEILING: Readonly<Record<Ceiling, string>> = {
  shareable: "public",
  personal: "internal",
  "local-only": "private",
  "secret-bearing": "sensitive",
};

/** Parse a legacy or canonical ceiling name into its legacy runtime rung. */
export function ceilingFromName(value: unknown): Ceiling | null {
  if (typeof value !== "string") return null;
  if ((CEILINGS as readonly string[]).includes(value)) return value as Ceiling;
  return CEILINGS.find((ceiling) => CANONICAL_CEILING[ceiling] === value) ?? null;
}

/**
 * True when a service-reported `effective_ceiling` names exactly the
 * rung `ceiling`, in either spelling. Any other value, including a
 * different rung's canonical name, is a mismatch.
 */
export function reportsCeiling(reported: unknown, ceiling: Ceiling): boolean {
  return reported === ceiling || reported === CANONICAL_CEILING[ceiling];
}

/** True for exactly the four canonical ceiling names. */
export function isCeiling(value: unknown): value is Ceiling {
  return typeof value === "string" && (CEILINGS as readonly string[]).includes(value);
}

/**
 * Corpus ids (#16880): staging-unit ids, the same shape the
 * search service accepts for a corpus scope and the stage
 * registry accepts for a unit — `[A-Za-z0-9._-]`, 1–128 chars.
 */
const CORPUS_ID = /^[A-Za-z0-9._-]{1,128}$/;

/** True for a well-formed corpus id. */
export function isCorpusId(value: unknown): value is string {
  return typeof value === "string" && CORPUS_ID.test(value);
}

/**
 * Launchpad user identities (#30921): the signed-in user's graph
 * identity as the Launchpad door states it — the same shape the
 * search service accepts (`atlas_core::launchpad`): 1–128 chars
 * of `[A-Za-z0-9._:-]` (hex graph keys and login-shaped ids).
 */
const LAUNCHPAD_USER = /^[A-Za-z0-9._:-]{1,128}$/;

/** True for a well-formed Launchpad user identity. */
export function isLaunchpadUser(value: unknown): value is string {
  return typeof value === "string" && LAUNCHPAD_USER.test(value);
}

/**
 * The canonical form of a corpus scope: sorted, deduplicated.
 * Scopes are sets — order and repetition carry no meaning — so
 * every key, request, and effective-scope comparison uses this
 * form (mirrors atlas-proto's `normalize_corpora`).
 */
export function normalizeCorpora(corpora: readonly string[]): string[] {
  return [...new Set(corpora)].sort();
}

/** The disclosure contexts a cached answer may be bound for (PR #12627 type layer). */
export type DisclosureContext = "fleet-internal" | "hosted-per-user" | "public-surface" | "local-owner";
/**
 * The one disclosure context this surface serves (#9096 §4/§10,
 * #12622): the hosted per-user surface, whose design ceiling is
 * `personal` — exactly the CEILING pin above, so stating the
 * context changes no behaviour today. It removes the silent
 * dependence on the search service's own default for unstated
 * contexts (an absent context is resolved per the receiving
 * surface's rule, never to this one), and it is part of the
 * result-cache key (key.ts), so a payload filtered for one
 * destination can never be served to another from cache.
 */
export const CONTEXT: DisclosureContext = "hosted-per-user";

export interface EmbedResponse {
  model: string;
  dims: number;
  vector: number[];
}

export class SpaceError extends Error {
  /** Surfaced to callers as a bad-upstream (502) failure. */
  status = 502;
}

/**
 * Validate an untrusted `/v1/embed` response against the pinned
 * space. Oracle: the constants above; anything else is a bug or a
 * misconfigured service and must fail the request loudly.
 */
export function validateEmbed(raw: unknown): EmbedResponse {
  if (typeof raw !== "object" || raw === null) {
    throw new SpaceError("embed response is not an object");
  }
  const r = raw as Record<string, unknown>;
  if (r.model !== EMBED_MODEL) {
    throw new SpaceError(`embed model ${JSON.stringify(r.model)} is not the pinned space ${EMBED_MODEL}`);
  }
  if (r.dims !== EMBED_DIMS) {
    throw new SpaceError(`embed dims ${JSON.stringify(r.dims)} is not the pinned width ${EMBED_DIMS}`);
  }
  if (!Array.isArray(r.vector) || r.vector.length !== EMBED_DIMS) {
    throw new SpaceError("embed vector length does not match the pinned width");
  }
  for (const x of r.vector) {
    if (typeof x !== "number" || !Number.isFinite(x)) {
      throw new SpaceError("embed vector contains a non-finite value");
    }
  }
  return { model: r.model, dims: r.dims, vector: r.vector as number[] };
}
