/**
 * The one search execution path (#6788): key the (normalized
 * query, k) pair under the pinned disclosure context (#12622)
 * and run it through the per-query Durable Object.
 *
 * Every surface that searches — the REST route and the MCP
 * endpoint (#8625) — calls this, so the ceiling/context pinning
 * and the cache keying can never drift between surfaces.
 */
import { queryKey } from "./key";
import { hotEmbedding, noteEmbeddingOutcome } from "./embed_hot_list";
import { extractCorpusWatermark, observeCorpusWatermark } from "./watermark";
import {
  CONTROL_LEASE_MS,
  forwardWatermarkToQueryCache,
  resolveCacheAuthorization,
  type ControlRecordSink,
} from "./control_record";
import { CEILING, CONTEXT, type Ceiling, type DisclosureContext } from "./space";
import { tryServeFromHotCache, type HotCacheReader, type SkipLog } from "./read_path";
import { ContentMiss, fetchContentByHash, type ServiceEnv } from "./service";
import type { WatermarkSource } from "./freshness";

export const DEFAULT_K = 10;
export const MAX_K = 50;

export function clampK(raw: unknown): number {
  const n = typeof raw === "number" ? Math.floor(raw) : DEFAULT_K;
  return Math.min(MAX_K, Math.max(1, Number.isFinite(n) ? n : DEFAULT_K));
}

/** The slice of the Worker environment the search path needs. */
export interface SearchEnv {
  QUERY_CACHE: DurableObjectNamespace;
  /**
   * Corpus watermark coordinating DO (#18630). Optional so test
   * environments without the binding keep the pre-A4 path exactly;
   * when present, every successful answer's
   * `versions.corpus_watermark` is observed into the keeper.
   */
  WATERMARK?: DurableObjectNamespace;
  /**
   * Hot-tier read deps (#13105). Absent by default — and no caller
   * provides them yet (tenant provisioning and the Turso
   * watermark source are follow-on work) — so the pre-cache path
   * below runs exactly as before. When present, a fresh Class B
   * row for the query key short-circuits the DO fan-out.
   */
  hotCache?: {
    reader: HotCacheReader;
    source: WatermarkSource;
    tenantId: string;
    nowSeconds?: () => number;
    onSkip?: (log: SkipLog) => void;
  };
}

/**
 * A Durable Object answer as a JSON object, or null when it is not one
 * (#7983 item 5). The DO is first-party, but its answers are spread into
 * the route's own envelope and their fields read, so a body that is not
 * an object (or not JSON) has to become this route's error envelope
 * rather than a thrown TypeError or a payload built from garbage.
 */
export async function doJsonObject(resp: Response): Promise<Record<string, unknown> | null> {
  let value: unknown;
  try {
    value = await resp.json();
  } catch {
    return null;
  }
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/** The error payload for a Durable Object answer that failed its shape check. */
export function malformedDoPayload(route: string): Record<string, unknown> {
  return { error: { code: "upstream_malformed", message: `query cache returned a malformed ${route} response` } };
}

export interface SearchOutcome {
  status: number;
  payload: Record<string, unknown>;
}

/**
 * Run one search. `query` must already be normalized and
 * non-empty (the callers' validation owns that); `k` must
 * already be clamped. The ceiling/context default to the
 * surface pins (the REST surface always searches under them);
 * the MCP surface passes its caller's policy ceiling. On success
 * the payload is the REST envelope `{ cache, key, query, result,
 * meta }`; on an upstream failure it is the Durable Object's
 * error payload, with its status.
 */
export async function executeSearch(
  env: SearchEnv,
  query: string,
  k: number,
  opts?: {
    ceiling?: Ceiling;
    context?: DisclosureContext;
    corpora?: readonly string[];
    /** #9092 A3 (issue #18629): skip every cache read; the fresh
     * result still refreshes the entry (design s5.3). */
    noCache?: boolean;
    /** #9092 A3: serve only a fresh entry. The hot tier is
     * freshness-gated, so it may still serve; the Durable Object
     * entry carries no watermark yet (A4/A5), so at the DO the
     * flag fails closed and the request runs (design s5.2 rule 4). */
    realtime?: boolean;
    /** Tenant identity for the bounded cache (#20619). Threaded
     * to the DO only together with `authorizedEpoch`. */
    tenant?: string;
    /** The policy epoch this request's authorization ran at
     * (#20619, #9083 authority). Threaded only with `tenant`. */
    authorizedEpoch?: number;
    /** The Launchpad user the answer is scoped to (#30921):
     * the signed-in user's graph identity, stated by the
     * gate-token holder (the Launchpad door). When present the
     * request runs under the Launchpad classification policy:
     * the service is asked for the widest pool bound
     * (secret-bearing) and the scope predicate decides at the
     * service's output boundary; the user is cache-key material
     * at both key layers, and the service's echoed scope is
     * verified before anything is served or cached. */
    launchpadUser?: string;
  },
): Promise<SearchOutcome> {
  const launchpadUser = opts?.launchpadUser;
  // A scoped request's ceiling is the pool bound, not the
  // admission rule: the scope predicate admits the user's own
  // private data, so the pool must not be pre-narrowed below it.
  // The service clamps the bound to this client's cap and the
  // reported effective ceiling is verified in service.ts — a
  // service whose cap is still the surface pin answers below the
  // bound and the request fails loudly (502), never silently
  // narrowed.
  const ceiling: Ceiling = launchpadUser !== undefined ? "secret-bearing" : (opts?.ceiling ?? CEILING);
  const context = opts?.context ?? CONTEXT;
  const corpora = opts?.corpora;
  // Tenant/epoch threading (#20619): both halves must resolve to
  // a cache authorization before either is threaded to the DO.
  // When the caller supplied either half but the pair does not
  // resolve, the request is unauthorized-for-cache: the DO read is
  // bypassed (no_cache) and no permissive default is invented.
  // When neither half was supplied the pre-threading path runs
  // exactly as before.
  const threadingSupplied = opts?.tenant !== undefined || opts?.authorizedEpoch !== undefined;
  const authorization = resolveCacheAuthorization({ tenant: opts?.tenant, authorizedEpoch: opts?.authorizedEpoch });
  const unauthorizedForCache = threadingSupplied && authorization === null;
  // Neither flag is key material (design s5.3): they change
  // whether the cache is used, never what a correct answer is,
  // so the DO key is identical with and without them. A resolved
  // authorization is key material (#10166): the tenant and the
  // policy epoch bind the entry, so tenants, scopes and epochs
  // never share one.
  const key = await queryKey({
    q: query,
    k,
    ceiling,
    context,
    corpora: corpora ?? [],
    ...(authorization === null ? {} : { tenant: authorization.tenant, policyEpoch: authorization.authorizedEpoch }),
    ...(launchpadUser === undefined ? {} : { launchpadUser }),
  });
  // The hot tier is not a Launchpad surface: its data-class
  // semantics are not the scope's classes, so a scoped request
  // never serves from it (fail closed), even though the key
  // would already separate scoped entries.
  if (env.hotCache && !opts?.noCache && launchpadUser === undefined) {
    const hot = env.hotCache;
    const outcome = await tryServeFromHotCache({
      store: hot.reader,
      source: hot.source,
      tenantId: hot.tenantId,
      cacheKey: key,
      dataClass: "B",
      nowSeconds: hot.nowSeconds ?? (() => Math.floor(Date.now() / 1000)),
      onSkip: hot.onSkip,
    });
    if (outcome.served) {
      const body = JSON.parse(new TextDecoder().decode(outcome.entry.payload)) as Record<string, unknown>;
      return { status: 200, payload: { cache: "hot", key, query, ...body } };
    }
  }
  const stub = env.QUERY_CACHE.get(env.QUERY_CACHE.idFromName(key));
  // Hot list (#34352): a hot query's embedding rides with the
  // request; the DO stores it and skips the service embed call.
  // A miss here changes nothing — the DO takes its normal path.
  const hot = await hotEmbedding(query);
  const resp = await stub.fetch("https://do/query", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      query,
      k,
      ceiling,
      context,
      ...(corpora === undefined ? {} : { corpora }),
      ...(launchpadUser === undefined ? {} : { launchpad_user: launchpadUser }),
      ...(opts?.noCache || unauthorizedForCache ? { no_cache: true } : {}),
      ...(opts?.realtime ? { realtime: true } : {}),
      ...(authorization !== null
        ? { tenant: authorization.tenant, authorized_epoch: authorization.authorizedEpoch }
        : {}),
      ...(hot === undefined ? {} : { embedding: hot }),
    }),
  });
  const payload = await doJsonObject(resp);
  if (payload === null) return { status: 502, payload: malformedDoPayload("query") };
  if (!resp.ok) return { status: resp.status, payload };
  const { outcome, ...rest } = payload;
  if (outcome !== "hit" && outcome !== "miss") return { status: 502, payload: malformedDoPayload("query") };
  // The DO's fill provenance feeds the hot list's admission
  // counter (#34352), and the internal field is stripped before
  // the answer leaves: `embed_source` is Worker bookkeeping, not
  // part of the response envelope. The vector that crossed the
  // threshold travels in the outcome's `fill_embedding` (also
  // internal, also stripped). Bookkeeping never fails a search.
  const meta = (rest as { meta?: Record<string, unknown> }).meta;
  if (meta && typeof meta === "object" && "embed_source" in meta) {
    const { embed_source, ...publicMeta } = meta as { embed_source?: unknown } & Record<string, unknown>;
    (rest as { meta?: unknown }).meta = publicMeta;
    const fillVector = (payload as { fill_embedding?: unknown }).fill_embedding;
    delete (rest as { fill_embedding?: unknown }).fill_embedding;
    await noteEmbeddingOutcome(query, embed_source, fillVector).catch(() => {});
  }
  const answer = { cache: outcome, key, query, ...rest };
  // A4 (#18630): the service reports versions.corpus_watermark on
  // each answer; the Worker keeps the highest value seen in its
  // coordinating DO. Best-effort — observation never fails a search.
  if (env.WATERMARK) await observeCorpusWatermark(env.WATERMARK, answer);
  // Control-record forwarding (#20619): for a cache-authorized
  // request, deliver the watermark this answer carried, and the
  // epoch the request was authorized at, into the per-query DO's
  // control record. Best-effort, like observation. Only a source
  // read is live evidence (#10166): a served hit carries the
  // watermark it was filled at, so forwarding it would renew the
  // lease on cached data alone and the entry could serve forever.
  // The lease therefore bounds how long an entry serves after the
  // last source read.
  if (authorization !== null && outcome === "miss") {
    const watermark = extractCorpusWatermark(answer);
    if (watermark !== null) {
      await forwardWatermarkToQueryCache(
        stub as unknown as ControlRecordSink,
        watermark,
        Date.now(),
        CONTROL_LEASE_MS,
        authorization.authorizedEpoch,
      );
    }
  }
  return { status: 200, payload: answer };
}

/** The slice of the Worker environment the Class A path needs. */
export interface ClassAContentEnv {
  /** The service client: the seam call reuses its auth headers. */
  service: ServiceEnv;
  /**
   * The tenant this read is attributed to in the skip log.
   * Tenant provisioning is follow-on work; the caller threads
   * the identity through, this path never resolves it.
   */
  tenantId: string;
  /** Skip-measurement sink; called only on a serve. */
  onSkip?: (log: SkipLog) => void;
}

/** Why a Class A read was not served from the seam. */
export type ClassAContentMissReason =
  /** The named hash is not 64 lowercase hex: never fetched. */
  | "malformed-hash"
  /**
   * The seam answered 404. Absent and undisclosed share the
   * server's 404 shape by contract, so the caller learns which
   * of the two it was from neither the reason nor the outcome.
   */
  | "content-miss"
  /**
   * The seam errored, answered unparseable bytes, or returned
   * bytes that do not hash back to the named hash: degrade to
   * the pre-cache search path with no error-surface change.
   */
  | "seam-unavailable";

export type ClassAContentOutcome =
  | { served: true; payload: Record<string, unknown>; log: SkipLog }
  | { served: false; reason: ClassAContentMissReason };

/**
 * The Class A hydration path (#13105 slice 3): consult the
 * content-by-hash seam first, record skip evidence on a serve,
 * and report a miss otherwise so the caller keeps the existing
 * /v1/search path exactly. This is the caller only — no route
 * changes, no D1 fill, no admission change.
 *
 * Class A entries are addressed by their hash by construction
 * (freshness.ts: the hash is the version, no TTL, no watermark
 * check), so a seam serve is fresh by definition and the skip
 * log carries the hash as both key and version. The seam
 * payload carries no fill time; the serve happens at read time,
 * so the logged age is 0.
 */
export async function fetchClassAContent(env: ClassAContentEnv, hash: string): Promise<ClassAContentOutcome> {
  let payload: Record<string, unknown>;
  try {
    ({ payload } = await fetchContentByHash(env.service, hash));
  } catch (e) {
    if (e instanceof ContentMiss) {
      return { served: false, reason: e.status === 400 ? "malformed-hash" : "content-miss" };
    }
    return { served: false, reason: "seam-unavailable" };
  }
  const log: SkipLog = {
    tenant: env.tenantId,
    key: hash,
    dataClass: "A",
    entryWatermark: hash,
    entryAge: 0,
    reason: "content-hash-match",
    degraded: false,
  };
  env.onSkip?.(log);
  return { served: true, payload, log };
}
