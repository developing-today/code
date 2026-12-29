# The Worker HTTP API

Source: [worker/src/index.ts](https://github.com/developing-today/code/blob/main/pkgs/atlas-search/worker/src/index.ts), [worker/src/version.ts](https://github.com/developing-today/code/blob/main/pkgs/atlas-search/worker/src/version.ts), [worker/src/version_registry.ts](https://github.com/developing-today/code/blob/main/pkgs/atlas-search/worker/src/version_registry.ts), [worker/src/search.ts](https://github.com/developing-today/code/blob/main/pkgs/atlas-search/worker/src/search.ts), [worker/src/cache_do.ts](https://github.com/developing-today/code/blob/main/pkgs/atlas-search/worker/src/cache_do.ts), [worker/src/watermark_do.ts](https://github.com/developing-today/code/blob/main/pkgs/atlas-search/worker/src/watermark_do.ts), [worker/src/body.ts](https://github.com/developing-today/code/blob/main/pkgs/atlas-search/worker/src/body.ts), [worker/src/key.ts](https://github.com/developing-today/code/blob/main/pkgs/atlas-search/worker/src/key.ts) — provenance only; this chapter is complete without following it.

The Worker is the hosted half of Atlas: a Cloudflare Worker named `atlas-search`, reached at `https://atlas-search.developing-today.workers.dev`, that fronts the laptop service described in [The service HTTP API](service-api.md) with a per-query cache and a pinned disclosure context. Routing is a hand-written `fetch` handler — exact method plus exact path matches, no router library, no trailing-slash handling, and no CORS handling anywhere.

```http
GET  /health
GET  /version
POST /v1/search
GET  /v1/cache/inspect?query=<query>&k=<k>
POST /v1/cache/purge
POST /mcp
POST /v1/admin/retained/audit
GET  /v1/admin/retained/compare?object=<id>&from=<version>&to=<version>
POST /v1/admin/retained/report
POST /v1/admin/retained/promote
```

That is the whole public surface: **10 public routes**, plus a catch-all 404 for everything else. Six further routes exist inside the Worker's Durable Objects — four on `QueryCache` (`QUERY_CACHE`) and two on `WatermarkCoordinator` (`WATERMARK`); they are internal and marked as such below. The four retained-object admin routes are gated like the others, answer 503 `retained_off` when no retained-object store is configured, and are covered in [Retained objects and retention classes](retained-objects.md).

## The shared gate

Every route except `GET /health` and `GET /version` is gated. REST/admin routes use the shared `GATE_TOKEN`; `/mcp` uses it only when the optional per-agent map is absent:

| Aspect       | Rule                                                                                                                                                                                                    |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Secret name  | `GATE_TOKEN` for REST/admin and legacy MCP; optional `AGENT_TOKENS` JSON secret for per-agent MCP authentication; optional `AGENT_POLICY` JSON secret for per-agent MCP ceilings and corpus allowlists. |
| Presentation | Header `Authorization: Bearer &lt;token&gt;`. The prefix check is the exact, case-sensitive string `Bearer `; anything else presents an empty token and fails.                                          |
| Comparison   | Both presented and configured tokens are SHA-256 digested and the 32 digest bytes XOR-folded; equal iff the fold is 0.                                                                                  |
| Failure      | Missing/invalid credentials → 401 before route execution.                                                                                                                                               |

MCP `AGENT_TOKENS` maps stable agent ids to distinct tokens; if configured, only a mapped credential can access `/mcp`, and the id is used for query audit logs. No request field or header can claim an identity. The REST/admin routes remain shared-gate routes. The outbound disclosure context remains pinned to `hosted-per-user`, while the optional `AGENT_POLICY` JSON secret (`src/mcp_policy.ts`) maps agent ids to per-agent ceilings (`shareable` or `personal`, defaulting to `personal`) and optional `corpora` allowlists (#16880); malformed `AGENT_POLICY` fails `/mcp` closed with HTTP 500 (`policy_misconfigured`), and the Worker verifies `effective_ceiling` and `effective_corpora` before serving or caching.

Where the gate sits in each route's validation order matters and differs by route; each route below states it.

## The shared error envelope and the body limit

Every Worker-generated error uses one envelope:

```json
{ "error": { "code": "<code>", "message": "<message>" } }
```

Two exceptions: the MCP endpoint answers with JSON-RPC error objects (see [The Atlas MCP server](mcp.md)), and upstream failures on the search path pass through the Durable Object's `query_failed` envelope (see "Upstream failures" below).

Request bodies are capped at 64 KiB (`MAX_SEARCH_BODY_BYTES = 64 * 1024`). A declared `Content-Length` over the cap is refused without reading; an undeclared body is read incrementally and cancelled at the cap. Over-cap → 413, code `payload_too_large`, message `body is larger than the 64 KiB limit`.

## `GET /health`

Open — no gate, checked before it. No body, no parameters read. The only response this route produces:

```json
{ "status": "ok", "service": "atlas-search-worker" }
```

with status 200. It is liveness only; it says nothing about the laptop service behind the Worker.

## `GET /version`

Open — no gate, answered with `/health` ahead of every gated route. No body, no parameters read; it reads no D1 or Durable Object state and no secret — only the `VERSION` variable and the `CF_VERSION_METADATA` binding. The base response this route produces:

```json
{ "ok": true, "service": "atlas-search", "version": "<deployed commit>" }
```

with status 200, where `version` is the deploy-stamped `VERSION` variable (trimmed), or `"unknown"` when the deploy was unstamped or the stamp is blank. This is the #15793 criterion-1 route: the edge probe reads its `version` field to name the commit the Worker was deployed from.

When the `CF_VERSION_METADATA` binding is present — bound as `[version_metadata]` in `wrangler.toml` and mirrored in `cloudflare.config.ts` (G4, #18610; design #9099 §6.1) — the answer also reports the Cloudflare version beside the stamped commit:

```json
{
  "ok": true,
  "service": "atlas-search",
  "version": "<deployed commit>",
  "cf_version_id": "<Cloudflare version id>",
  "cf_version_tag": "<version tag>"
}
```

`cf_version_id` appears only when the binding's `id` is a non-empty string (trimmed first); `cf_version_tag` appears only when the upload also carried a non-empty `tag`. An untagged upload therefore reports the id alone, and without the binding — or with an empty id — the answer is exactly the three-field #15793 shape above. A non-GET method on this path is refused 405, code `method_not_allowed`, message `use GET for /version`.

The deploy behind a version is recorded separately from this route: every upload, promotion and rollback is appended to the `atlas_versions` registry by the deploy step (see [Release and rollout](../development/release-and-rollout.md)).

## `POST /v1/search`

The gated search route. Validation order is fixed — the gate is checked **before the body is read**, then the body chain runs:

| Order | Check                                                          | Failure                                                          |
| ----- | -------------------------------------------------------------- | ---------------------------------------------------------------- |
| 1     | Gate token                                                     | 401, `unauthorized`, `missing or invalid gate token`             |
| 2     | Body ≤ 64 KiB                                                  | 413, `payload_too_large`, `body is larger than the 64 KiB limit` |
| 3     | Body parses as JSON                                            | 400, `bad_request`, `body must be JSON`                          |
| 4     | Parsed body is an object (JSON `null` parses, then fails here) | 400, `bad_request`, `body must be a JSON object`                 |
| 5     | `query` is a string                                            | 400, `bad_request`, `query must be a string`                     |
| 6     | `query` non-empty **after normalization**                      | 400, `bad_request`, `query must not be empty`                    |

Normalization is NFC, trim, and collapse of every whitespace run to one space — so a whitespace-only query passes check 5 and fails check 6. Case is preserved; the fan-out is case-sensitive. `Content-Type` is not checked: the body is read as text and parsed regardless of header.

Request:

```json
{ "query": "queue broker lease expiry", "k": 10 }
```

`k` is optional and clamped by `clampK` (below).

Two more body fields steer the cache itself, both booleans defaulting to `false`, both part of the shared versioned query-parameter contract, and both accepted on this route since #18629: `no_cache` skips every cache read — the search runs, and its fresh result refreshes the cache entry — and `realtime` serves only a fresh cache entry, so a stale (or unproven-fresh) entry is never served and the search runs and refreshes it. Neither flag is cache-key material: they change whether the cache is used, never what a correct answer is, so the cache key is identical with and without them. The MCP `search` tool takes the same two arguments (see [The Atlas MCP server](mcp.md)); the service-side meaning of both fields is in [The service HTTP API](service-api.md).

Success is 200 with the search envelope:

```json
{
  "cache": "miss",
  "key": "<64-hex-char SHA-256 cache key>",
  "query": "queue broker lease expiry",
  "result": { "<the service's search result, passed through verbatim>" },
  "meta": {
    "created_at": "<ISO-8601>",
    "searched_at": "<ISO-8601>",
    "hit_count": 0,
    "embed_ms": 41,
    "search_ms": 6123,
    "dims": 768,
    "model": "Snowflake/snowflake-arctic-embed-m-v2.0"
  }
}
```

`cache` is `miss` when this call ran the fan-out and `hit` when the Durable Object cache served it. `result` is whatever the laptop service returned — the Worker treats it as opaque and does not validate its inner shape beyond the `effective_ceiling` check described in [The service and the Worker](../concepts/service-and-worker.md). (The service's own result shape carries fields such as `status`, `effective_ceiling`, `total_results`, `job_id` and `next_cursor`; those are the service's fields, passed through inside `result`, not the Worker's — the Worker has no job protocol of its own.)

## `GET /v1/cache/inspect`

The operator and audit surface: metadata readback for one cache entry, without running a search. Gated (failure → the same 401 as above). Parameters arrive in the query string:

| Parameter | Required | Rule                                                                                                                                                        |
| --------- | -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `query`   | yes      | Missing or empty parameter → 400, `bad_request`, `query parameter is required`. After normalization, empty → 400, `bad_request`, `query must not be empty`. |
| `k`       | no       | Read as a number, then `clampK`. Absent → 10; non-numeric → 10 (see `clampK`).                                                                              |

The route computes the cache key, opens the cache object for that key, and merges its metadata into the response. When no entry exists, the whole answer is:

```json
{ "key": "<cache key>", "query": "<normalized query>", "exists": false }
```

When an entry exists, the forwarded metadata is:

```json
{
  "exists": true,
  "query": "<stored query>",
  "k": 10,
  "has_embedding": true,
  "embedding_dims": 768,
  "embedding_valid": true,
  "has_result": true,
  "result_bytes": 12345,
  "created_at": "<ISO-8601>",
  "searched_at": "<ISO-8601 or null>",
  "embed_ms": 41,
  "search_ms": 6123,
  "hit_count": 3
}
```

`embedding_dims` is 0 when there is no embedding or it does not parse; `embedding_valid` means exactly: dimensions equal 768 and every component is finite. Metadata only — inspect never returns the result body or the embedding vector, only presence, dimensions, validity and byte size.

## `POST /v1/cache/purge`

Gated, with the gate checked before the body is read, and a validation chain identical to `POST /v1/search` (413, then the four 400s, in the same order with the same codes and messages). Body:

```json
{ "query": "queue broker lease expiry", "k": 10 }
```

The route computes the cache key and deletes that one entry. Response, 200:

```json
{ "key": "<cache key>", "query": "<normalized query>", "purged": true }
```

`purged` is true if and only if an entry existed. Purge is exact-key only: there is no prefix or enumeration purge, deliberately — the key is a SHA-256 digest, and enumeration would need a separate index.

## `POST /mcp`

The path `/mcp` matches regardless of method, and the method check runs **before** the gate: a non-POST request gets 405 — code `method_not_allowed`, message `the MCP endpoint accepts POST only`, plus the response header `Allow: POST` — even without a token. A POST without a valid gate token gets the shared 401. A gated POST is delegated to the MCP handler, whose full protocol is [The Atlas MCP server](mcp.md).

## `clampK`: how `k` is read on every surface

One function clamps the result depth on every Worker surface — REST search body, REST purge body, inspect query parameter, and MCP tool arguments:

| Input                                                                                                     | Result                                                                             |
| --------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| A JSON number                                                                                             | Floored (`10.9` → 10), then clamped to [1, 50]: 0 and negatives → 1, over 50 → 50. |
| A non-finite number (`NaN`, `Infinity` — reachable through the inspect route's numeric coercion)          | 10                                                                                 |
| Anything that is not a JSON number — a numeric string such as `"20"`, a boolean, null, or an absent field | 10                                                                                 |

The defaults behind the table: `DEFAULT_K = 10`, `MAX_K = 50`. Because the clamped `k` is a field of the cache key, different clamped values are different cache entries.

## Upstream failures: the `query_failed` passthrough

Search execution runs inside the cache Durable Object. Any exception inside it is caught and returned as:

```json
{ "error": { "code": "query_failed", "message": "<the error's message>" } }
```

with HTTP status taken from the error when it carries one, else 500. The two error kinds the service client raises both carry 502 — an unreachable or misbehaving laptop service, and an embed response that fails validation against the pinned Snowflake space — so in practice a REST search failure is **502 `query_failed`**, and only a genuinely unexpected internal error surfaces as **500**. The status and payload pass through the search execution path unchanged to the REST caller. (MCP callers see the same payload differently: wrapped in an `isError: true` result over HTTP 200 — see [The Atlas MCP server](mcp.md).) One failure detail worth knowing: a failed search caches nothing beyond a possibly stored embedding, so a retry after the service recovers does not re-embed.

## Status codes, all of them

| Status | Code                                    | Produced by                                                                                                                                                                                                                                      |
| ------ | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 200    | —                                       | Health, `/version`, search success, inspect, purge, and `/v1/admin/retained/*` success.                                                                                                                                                          |
| 400    | `bad_request`                           | Unparseable JSON body; non-object body; `query` not a string; `query` empty after normalization; missing or empty inspect `query` parameter.                                                                                                     |
| 401    | `unauthorized`                          | Gate failure on any gated route.                                                                                                                                                                                                                 |
| 404    | `not_found`                             | The catch-all for unmatched paths and wrong methods on `/health`, `/v1/search`, `/v1/cache/inspect`, and `/v1/cache/purge` (message: `no route`); also `unknown_retention_class` and missing retained-object versions on `/v1/admin/retained/*`. |
| 405    | `method_not_allowed`                    | Wrong method on `/mcp` (non-POST, with `Allow: POST`), `/version` (non-GET; `use GET for /version`), or `/v1/admin/retained/{audit,compare,report,promote}` (`use POST for audit, report and promote, GET for compare`).                         |
| 409    | `family_mismatch` / domain error        | Retained-object state conflict (`RetainedObjectError`, `family_mismatch`, or non-404 `RetentionReportError`) on `/v1/admin/retained/*`.                                                                                                          |
| 413    | `payload_too_large`                     | Body over the 64 KiB cap, on any route that reads a body.                                                                                                                                                                                        |
| 500    | `query_failed` / `policy_misconfigured` | Unexpected error inside the cache object with no status of its own (`query_failed`), or malformed `AGENT_POLICY` JSON on `/mcp` (`policy_misconfigured`, message `the agent policy is malformed`).                                               |
| 502    | `query_failed`                          | Upstream service, embedding-space, or malformed Durable Object payload failure.                                                                                                                                                                  |
| 503    | `retained_off`                          | Retained-object admin route called when the `RETAINED` binding is not configured (`no retained-object store is configured`).                                                                                                                     |

## Internal routes: the `QueryCache` Durable Object

**Internal — not reachable from the public internet.** These four routes exist only on synthetic `https://do/…` URLs, invoked by the Worker itself through the `QUERY_CACHE` binding, one object instance per cache key. No gate token is checked inside the object; the public routes above are the only gate.

| Method and path       | Caller                                              | Behaviour                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Response                                                               |
| --------------------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| `POST /query`         | The search execution path                           | Body `{ "query": …, "k": … }`. Runs the check-and-fill: serve a complete entry as a hit, otherwise embed, persist the embedding, search, persist the result. The body may also thread a cache authorization — `tenant` plus `authorized_epoch`; when either half is present both must be well-formed, or the request is refused with 400 before anything is stored. A threaded request is keyed under tenant-and-epoch material (tenant key schema 5) and takes the bounded path: its entry serves only when the object's control record admits it, and a result is stored only when the decision admits it and it fits 256 KiB. | 200 with the outcome, or the `query_failed` envelope.                  |
| `POST`/`GET /control` | The search execution path (control-record producer) | POST applies one control event — watermark, policy or lease — to the object's durable control record; a skipped sequence sets the record's gap flag and fails it closed, duplicates are ignored, and a malformed event is refused with 400. GET returns the record. Any other method on this path is 405.                                                                                                                                                                                                                                                                                                                        | 200 with `{ "record": … }`.                                            |
| `GET /inspect`        | `GET /v1/cache/inspect`                             | Metadata readback for the entry, including its stamp (the policy epoch and watermark its fill was justified under) and the object's control record.                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | 200 with the metadata object.                                          |
| `POST /purge`         | `POST /v1/cache/purge`                              | Deletes the object's single entry row.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | 200 with `{ "purged": &lt;bool&gt; }`.                                 |
| anything else         | —                                                   | —                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | 404 with `{ "error": { "code": "not_found", "message": "no route" } }` |

## Internal routes: the `WatermarkCoordinator` Durable Object

**Internal — not reachable from the public internet.** These two routes exist only on synthetic `https://do/…` URLs, invoked by the Worker through the `WATERMARK` binding on a single named instance (`idFromName("global")`) that holds the monotonic corpus watermark across cache objects. No gate token is checked inside the object.

| Method and path | Caller                    | Behaviour                                                                                                                                                                                                                                           | Response                                                               |
| --------------- | ------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| `GET /current`  | The search execution path | Reads the stored monotonic corpus watermark (`null` before any observation).                                                                                                                                                                        | 200 with `{ "corpus_watermark": &lt;number                             | null&gt; }`.                            |
| `POST /observe` | The search execution path | Body `{ "corpus_watermark": &lt;value&gt; }`. Monotonically advances the stored watermark; lower values are ignored (`ignored-lower`) and non-JSON bodies fail with 400 (`{ "error": { "code": "bad_request", "message": "body must be JSON" } }`). | 200 with `{ "corpus_watermark": &lt;number                             | null&gt;, "outcome": &lt;string&gt; }`. |
| anything else   | —                         | —                                                                                                                                                                                                                                                   | 404 with `{ "error": { "code": "not_found", "message": "no route" } }` |

## Worked example

A gated search, then the audit readback for the same entry:

```http
POST /v1/search
Authorization: Bearer <gate token>
Content-Type: application/json

{ "query": "  queue   broker lease  " }
```

The query normalizes to `queue broker lease`, `k` defaults to 10, and the answer carries `cache: "miss"` the first time and `cache: "hit"` on every repeat — including a repeat that arrives through the MCP `search` tool, because both surfaces share this execution path and this cache. Then:

```http
GET /v1/cache/inspect?query=queue%20broker%20lease
Authorization: Bearer <gate token>
```

returns the entry's metadata with `hit_count` counting the hits so far.

## Exit codes

None: the Worker is a hosted HTTP surface with no process interface. Its deploy and test commands (`wrangler dev`, `vitest run`, the `cf` versions flow) belong to [Configuration and environment](configuration.md) and the operations chapters.
