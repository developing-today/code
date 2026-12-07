/**
 * atlas-search Worker (#6788): the cross-database search surface.
 *
 * Drew's spec: a Worker that pulls all databases for search; for
 * each query it stores a Durable Object, automatically inserts
 * the query as an embedding, and caches the result indefinitely.
 *
 * The Worker itself holds no database credentials: fan-out,
 * embedding, and merge live in the fleet search service (see
 * service.ts); this Worker's jobs are the inbound gate, query
 * normalization/keying, and the per-query Durable Object cache.
 *
 * Routes:
 *   GET  /health                    (open; liveness only)
 *   GET  /version                   (open; deployed commit, #15793)
 *   POST /v1/search  {query, k?, session?, no_cache?, realtime?} (gated) -> miss or hit envelope
 *   GET  /v1/cache/inspect?query=&k= (gated) -> DO metadata readback
 *   POST /v1/cache/purge {query, k?} (gated) -> delete one cached query
 *   POST /mcp                       (gated) -> MCP endpoint (#8625; src/mcp.ts)
 *   POST /v1/admin/retained/audit {object, version} (gated) -> pin a version for audit (#9140)
 *   GET  /v1/admin/retained/compare?object=&from=&to= (gated) -> before/after report (#9140)
 *   POST /v1/admin/retained/report  (gated) -> on-demand retention dry-run report (#9140)
 *   POST /v1/admin/retained/promote {class} (gated) -> move a class to live-cold once earned (#9140)
 *
 * Cron (wrangler.toml [triggers]): each scheduled event runs one retention
 * cycle (#9140 slice 7) when a RETAINED binding exists; otherwise nothing.
 */
import { readTextUpTo } from "./body";
import { QueryCache } from "./cache_do";
import { normalizeQuery, queryKey } from "./key";
import { handleMcp } from "./mcp";
import { authenticateMcpAgent } from "./mcp_auth";
import { ceilingForAgent, corporaForAgent, parseAgentPolicy } from "./mcp_policy";
import { clampK, DEFAULT_K, doJsonObject, executeSearch, malformedDoPayload } from "./search";
import { AuditError, compareAudited, pinForAudit } from "./audit_report";
import { RetainedObjectError } from "./retained_object";
import { promoteClass, RetentionReportError, runRetentionReport, runScheduledCycle } from "./retention_report";
import { recordSearch, validSession } from "./search_history";
import { recordArchivedAnswer, type ArchiveSink } from "./query_archive";
import { CEILING, CONTEXT, EMBED_MODEL } from "./space";
import { versionAnswer } from "./version";
import { WatermarkCoordinator } from "./watermark_do";

export { QueryCache, WatermarkCoordinator };

export interface Env {
  QUERY_CACHE: DurableObjectNamespace;
  /** Corpus watermark coordinating DO (#18630, design §5.1): keeps
   * the highest corpus_watermark the service has reported. */
  WATERMARK: DurableObjectNamespace;
  /** D1 tenant hot cache binding (#9134 §5, #13100); optional so a
   * deploy without the database provisioned still typechecks and
   * runs the pre-cache path. */
  HOT_CACHE?: D1Database;
  /** Hot-cache master flag; only the literal "true" enables it. */
  HOT_CACHE_ENABLED?: string;
  /** Retained objects (#9140): search history for callers that name a
   * session, kept only while its class is enabled there, and the admin
   * audit set the comparison report reads. */
  RETAINED?: D1Database;
  /** Cold-tier archive sink (#9099 §4.2, slice G3): the daily
   * query-archive files' store, provisioned with the §B backup mesh;
   * absent until then, in which case no served answer is archived. */
  ARCHIVE_SINK?: ArchiveSink;
  GATE_TOKEN: string;
  /** Optional secret JSON object mapping stable agent ids to MCP bearer tokens. */
  AGENT_TOKENS?: string;
  /** Optional JSON object mapping stable agent ids to per-agent query
   * ceilings (#8625 slice: ceilings); absent entries default to the
   * surface pin. Malformed policy fails the MCP route closed. */
  AGENT_POLICY?: string;
  /** The commit this deployment was built from, stamped per deploy at
   * build time (cloudflare.config.ts; #15793 criterion 1); absent or
   * blank when the deploy was unstamped, in which case /version
   * answers "unknown". */
  VERSION?: string;
  /** Cloudflare version metadata for this deploy (G4, #18610),
   * bound as CF_VERSION_METADATA in wrangler.toml /
   * cloudflare.config.ts; /version reports its id and tag beside
   * the stamped commit. Absent on deploys without the binding. */
  CF_VERSION_METADATA?: { id: string; tag?: string };
  SERVICE_BASE: string;
  SERVICE_TOKEN: string;
  ACCESS_CLIENT_ID: string;
  ACCESS_CLIENT_SECRET: string;
}

function errorJson(status: number, code: string, message: string): Response {
  return Response.json({ error: { code, message } }, { status });
}

/** A positive whole version number, or undefined. */
function versionNumber(value: unknown): number | undefined {
  const n = typeof value === "string" && /^[0-9]{1,15}$/.test(value) ? Number(value) : value;
  return typeof n === "number" && Number.isSafeInteger(n) && n >= 1 ? n : undefined;
}

/** The admin retained-object routes (#9140 slices 5 and 6). */
async function retainedAdmin(req: Request, env: Env, url: URL): Promise<Response> {
  const db = env.RETAINED;
  if (!db) return errorJson(503, "retained_off", "no retained-object store is configured");
  try {
    if (req.method === "POST" && url.pathname === "/v1/admin/retained/audit") {
      const raw = await readTextUpTo(req);
      if (raw === null) return errorJson(413, "payload_too_large", "body is larger than the 64 KiB limit");
      let body: unknown;
      try {
        body = JSON.parse(raw);
      } catch {
        return errorJson(400, "bad_request", "body must be JSON");
      }
      const { object, version } = (typeof body === "object" && body !== null ? body : {}) as {
        object?: unknown;
        version?: unknown;
      };
      const v = versionNumber(version);
      if (typeof object !== "string" || object.length === 0 || v === undefined) {
        return errorJson(400, "bad_request", "object must be a non-empty string and version a positive integer");
      }
      return Response.json(await pinForAudit(db, object, v));
    }
    if (req.method === "GET" && url.pathname === "/v1/admin/retained/compare") {
      const object = url.searchParams.get("object");
      const from = versionNumber(url.searchParams.get("from"));
      const to = versionNumber(url.searchParams.get("to"));
      if (!object || from === undefined || to === undefined) {
        return errorJson(400, "bad_request", "object, from and to are required; from and to are positive integers");
      }
      return Response.json(await compareAudited(db, object, from, to));
    }
    if (req.method === "POST" && url.pathname === "/v1/admin/retained/report") {
      // On-demand only: these reports never count toward promotion.
      return Response.json(await runRetentionReport(db, `on-demand-${crypto.randomUUID()}`, "on-demand"));
    }
    if (req.method === "POST" && url.pathname === "/v1/admin/retained/promote") {
      // The reviewed step (design §6): a class goes live only on this call,
      // and only once its two latest scheduled reports agree.
      const raw = await readTextUpTo(req);
      if (raw === null) return errorJson(413, "payload_too_large", "body is larger than the 64 KiB limit");
      let body: unknown;
      try {
        body = JSON.parse(raw);
      } catch {
        return errorJson(400, "bad_request", "body must be JSON");
      }
      const name = (typeof body === "object" && body !== null ? body : {}) as { class?: unknown };
      if (typeof name.class !== "string" || name.class.length === 0) {
        return errorJson(400, "bad_request", "class must be a non-empty string");
      }
      const earned = await promoteClass(db, name.class);
      return Response.json({ class: name.class, mode: "live-cold", promoted_from: earned });
    }
  } catch (error) {
    if (error instanceof AuditError) {
      return errorJson(error.code === "family_mismatch" ? 409 : 404, error.code, error.message);
    }
    if (error instanceof RetainedObjectError) return errorJson(409, error.code, error.message);
    if (error instanceof RetentionReportError) {
      return errorJson(error.code === "unknown_retention_class" ? 404 : 409, error.code, error.message);
    }
    throw error;
  }
  const known = [
    "/v1/admin/retained/audit",
    "/v1/admin/retained/compare",
    "/v1/admin/retained/report",
    "/v1/admin/retained/promote",
  ];
  if (!known.includes(url.pathname)) return errorJson(404, "not_found", "no route");
  return errorJson(405, "method_not_allowed", "use POST for audit, report and promote, GET for compare");
}

/** Constant-time bearer comparison (via digests, so length-safe). */
async function gateOk(env: Env, req: Request): Promise<boolean> {
  const auth = req.headers.get("Authorization") ?? "";
  const presented = auth.startsWith("Bearer ") ? auth.slice(7) : "";
  if (!presented || !env.GATE_TOKEN) return false;
  const enc = new TextEncoder();
  const [a, b] = await Promise.all([
    crypto.subtle.digest("SHA-256", enc.encode(presented)),
    crypto.subtle.digest("SHA-256", enc.encode(env.GATE_TOKEN)),
  ]);
  const av = new Uint8Array(a);
  const bv = new Uint8Array(b);
  let diff = 0;
  for (let i = 0; i < av.length; i++) diff |= av[i] ^ bv[i];
  return diff === 0;
}

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);

    if (req.method === "GET" && url.pathname === "/health") {
      return Response.json({ status: "ok", service: "atlas-search-worker" });
    }

    if (url.pathname === "/version") {
      // #15793 criterion 1: unauthenticated, with /health ahead of every
      // gated route — it reads no state and no secret.
      if (req.method !== "GET") return errorJson(405, "method_not_allowed", "use GET for /version");
      return Response.json(versionAnswer(env));
    }

    if (req.method === "POST" && url.pathname === "/v1/search") {
      if (!(await gateOk(env, req))) {
        return errorJson(401, "unauthorized", "missing or invalid gate token");
      }
      // #11331: bounded read; the route only needs { query, k }.
      const raw = await readTextUpTo(req);
      if (raw === null) {
        return errorJson(413, "payload_too_large", "body is larger than the 64 KiB limit");
      }
      let body: {
        query?: unknown;
        k?: unknown;
        session?: unknown;
        no_cache?: unknown;
        realtime?: unknown;
        tenant?: unknown;
        authorized_epoch?: unknown;
      };
      try {
        body = JSON.parse(raw) as typeof body;
      } catch {
        return errorJson(400, "bad_request", "body must be JSON");
      }
      // `null` is valid JSON, so the parse guard above lets it through;
      // every property read below would throw out of the handler and
      // surface as a platform 500 instead of this route's envelope
      // (#6879). Reject non-object bodies before dereferencing.
      if (typeof body !== "object" || body === null) {
        return errorJson(400, "bad_request", "body must be a JSON object");
      }
      if (typeof body.query !== "string") {
        return errorJson(400, "bad_request", "query must be a string");
      }
      const query = normalizeQuery(body.query);
      if (!query) return errorJson(400, "bad_request", "query must not be empty");
      const session = body.session === undefined ? undefined : validSession(body.session) ? body.session : null;
      if (session === null) {
        return errorJson(400, "bad_request", "session must be 1 to 128 of A-Z, a-z, 0-9, '.', '_', ':' or '-'");
      }
      // Cache flags (#9092 A3, issue #18629; design s5.3): absent
      // = false, present must be a boolean — a stated flag of the
      // wrong shape is refused, never silently dropped.
      if (body.no_cache !== undefined && typeof body.no_cache !== "boolean") {
        return errorJson(400, "bad_request", "no_cache must be a boolean");
      }
      if (body.realtime !== undefined && typeof body.realtime !== "boolean") {
        return errorJson(400, "bad_request", "realtime must be a boolean");
      }
      // Tenant + authorized epoch (#20619): present must be
      // well-formed; absent either means the fill is stored
      // stamp-less (unauthorized-for-cache), never a default.
      if (body.tenant !== undefined && (typeof body.tenant !== "string" || body.tenant.length === 0 || body.tenant.length > 128)) {
        return errorJson(400, "bad_request", "tenant must be a non-empty string of at most 128 chars");
      }
      if (
        body.authorized_epoch !== undefined &&
        (typeof body.authorized_epoch !== "number" || !Number.isSafeInteger(body.authorized_epoch) || body.authorized_epoch < 0)
      ) {
        return errorJson(400, "bad_request", "authorized_epoch must be a non-negative integer");
      }
      const k = clampK(body.k);
      const { status, payload } = await executeSearch(env, query, k, {
        noCache: body.no_cache === true,
        realtime: body.realtime === true,
        tenantId: typeof body.tenant === "string" ? body.tenant : undefined,
        authorizedEpoch: typeof body.authorized_epoch === "number" ? body.authorized_epoch : undefined,
      });
      if (status === 200) {
        // Query archive (#9099 §4, slice G3) is best effort and covers
        // every answered search, session or not: it never changes or
        // fails the answer.
        try {
          await recordArchivedAnswer(env.RETAINED, env.ARCHIVE_SINK, {
            queryId: `q-${crypto.randomUUID()}`,
            query,
            parameters: { k, ceiling: CEILING, context: CONTEXT, corpora: [] },
            versions: {
              search_build: null,
              worker: versionAnswer(env).version,
              embedder: EMBED_MODEL,
              corpus_watermark: null,
              registry_digest: null,
            },
            result: payload.result,
          });
        } catch (error) {
          console.warn(`query archive not recorded: ${(error as Error).message}`);
        }
      }
      if (status === 200 && session !== undefined) {
        // Search history (#9140 slice 3) is best effort: it never changes
        // or fails the answer.
        try {
          await recordSearch(env.RETAINED, {
            session,
            query,
            k,
            key: String(payload.key),
            cache: payload.cache === "hit" ? "hit" : "miss",
            result: payload.result,
          });
        } catch (error) {
          console.warn(`search history not recorded: ${(error as Error).message}`);
        }
      }
      return Response.json(payload, { status });
    }

    if (req.method === "GET" && url.pathname === "/v1/cache/inspect") {
      if (!(await gateOk(env, req))) {
        return errorJson(401, "unauthorized", "missing or invalid gate token");
      }
      const q = url.searchParams.get("query");
      if (!q) return errorJson(400, "bad_request", "query parameter is required");
      const query = normalizeQuery(q);
      // Same post-normalization check as POST /v1/search (#6937): a
      // whitespace-only query is empty once normalized and must not be
      // keyed or reach a Durable Object.
      if (!query) return errorJson(400, "bad_request", "query must not be empty");
      const k = clampK(Number(url.searchParams.get("k") ?? DEFAULT_K));
      const key = await queryKey({ q: query, k, ceiling: CEILING, context: CONTEXT, corpora: [] });
      const stub = env.QUERY_CACHE.get(env.QUERY_CACHE.idFromName(key));
      const resp = await stub.fetch("https://do/inspect");
      const meta = await doJsonObject(resp);
      if (meta === null) return Response.json(malformedDoPayload("inspect"), { status: 502 });
      if (!resp.ok) return Response.json(meta, { status: resp.status });
      return Response.json({ key, query, ...meta });
    }

    if (req.method === "POST" && url.pathname === "/v1/cache/purge") {
      if (!(await gateOk(env, req))) {
        return errorJson(401, "unauthorized", "missing or invalid gate token");
      }
      const raw = await readTextUpTo(req);
      if (raw === null) {
        return errorJson(413, "payload_too_large", "body is larger than the 64 KiB limit");
      }
      let body: { query?: unknown; k?: unknown };
      try {
        body = JSON.parse(raw) as typeof body;
      } catch {
        return errorJson(400, "bad_request", "body must be JSON");
      }
      if (typeof body !== "object" || body === null) {
        return errorJson(400, "bad_request", "body must be a JSON object");
      }
      if (typeof body.query !== "string") {
        return errorJson(400, "bad_request", "query must be a string");
      }
      const query = normalizeQuery(body.query);
      if (!query) return errorJson(400, "bad_request", "query must not be empty");
      const k = clampK(body.k);
      const key = await queryKey({ q: query, k, ceiling: CEILING, context: CONTEXT, corpora: [] });
      const stub = env.QUERY_CACHE.get(env.QUERY_CACHE.idFromName(key));
      const resp = await stub.fetch("https://do/purge", { method: "POST" });
      const result = await doJsonObject(resp);
      if (result !== null && !resp.ok) return Response.json(result, { status: resp.status });
      if (result === null || typeof result.purged !== "boolean") {
        return Response.json(malformedDoPayload("purge"), { status: 502 });
      }
      return Response.json({ key, query, purged: result.purged });
    }

    if (url.pathname.startsWith("/v1/admin/retained/")) {
      if (!(await gateOk(env, req))) {
        return errorJson(401, "unauthorized", "missing or invalid gate token");
      }
      return retainedAdmin(req, env, url);
    }

    if (url.pathname === "/mcp") {
      // The MCP endpoint (#8625; src/mcp.ts) is POST-only and
      // sits behind the same gate as /v1/*. The gate runs here
      // so mcp.ts owns the JSON-RPC layer only.
      if (req.method !== "POST") {
        const resp = errorJson(405, "method_not_allowed", "the MCP endpoint accepts POST only");
        resp.headers.set("Allow", "POST");
        return resp;
      }
      const agentId = await authenticateMcpAgent(req.headers.get("Authorization"), env.GATE_TOKEN, env.AGENT_TOKENS);
      if (!agentId) {
        return errorJson(401, "unauthorized", "missing or invalid MCP agent token");
      }
      // The ceiling travels with the request (never caller-chosen):
      // policy names it per agent, defaulting to the surface pin. A
      // malformed policy fails the route closed — serving under an
      // unknown ceiling rule is worse than serving nothing.
      let ceiling: ReturnType<typeof ceilingForAgent> = CEILING;
      let corpora: ReturnType<typeof corporaForAgent>;
      if (env.AGENT_POLICY !== undefined) {
        const table = parseAgentPolicy(env.AGENT_POLICY);
        if (!table) {
          return errorJson(500, "policy_misconfigured", "the agent policy is malformed");
        }
        ceiling = ceilingForAgent(table, agentId);
        corpora = corporaForAgent(table, agentId);
      }
      return handleMcp(req, env, agentId, ceiling, corpora);
    }

    return errorJson(404, "not_found", "no route");
  },

  /** One retention cycle per cron event (#9140 slice 7); a no-op with no RETAINED binding. */
  async scheduled(controller: ScheduledController, env: Env): Promise<void> {
    if (!env.RETAINED) return;
    const cycle = await runScheduledCycle(env.RETAINED, controller.scheduledTime);
    console.log(
      JSON.stringify({
        event: "retention_cycle",
        run_id: cycle.run_id,
        ran: cycle.ran,
        retired: cycle.retired.length,
        deferred: cycle.deferred,
      }),
    );
  },
};
