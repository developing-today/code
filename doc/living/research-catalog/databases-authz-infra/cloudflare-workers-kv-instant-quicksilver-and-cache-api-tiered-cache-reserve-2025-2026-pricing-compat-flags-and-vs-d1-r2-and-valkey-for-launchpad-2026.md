# Cloudflare Workers KV Instant (Quicksilver v2) & Cache API / Smart Tiered Cache / Cache Reserve (2025–2026): Pricing, Compat-Flag Traps, and Trade-Offs vs. D1, R2, Durable Objects & Valkey for `launchpad`, `id`, and `fleet`

- **Category:** Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Status:** Living Research Entry (verified December 2026)
- **Tracking:** `Refs #20785`
- **Target Systems:** `launchpad` (edge routing, feature flags, tenant config, HTTP caching), `id` (JWKS / public key & session revocation lookup), `fleet` (edge artifact & metadata caching)

## 1. Executive Summary

Between early 2025 and December 2026, Cloudflare's edge key-value and HTTP caching stack underwent three structural shifts that directly affect `launchpad`, `id`, and `fleet`:

1. **Classic Workers KV backend redesign (Aug 2025) and Workers KV Instant powered by Quicksilver v2 (Oct 1, 2026 Private Beta):** Following the June 12, 2025 outage, Cloudflare re-architected Classic Workers KV's redundant storage backend to remove single points of failure. In October 2026, Cloudflare introduced **Workers KV Instant** (`"mode": "instant"`), backed by Quicksilver v2, delivering **sub-2ms p99 read latencies** (**100x faster p99 reads** than Classic KV with zero cold-read penalties) and **250ms global replication** across **300+ edge locations**. Its pricing and constraints invert Classic KV: reads are 60% cheaper (`$0.20 / million`), while writes/deletes/lists cost `$0.10 / operation` and storage costs `$100 / MB-month` under a strict **1 MB / 10,000-key** ceiling.
2. **Workers vs. Cache Rules compatibility-flag trap (Apr–May 2025, documented May 2026):** While documented precedence is **Workers script settings > Cache Rules > Page Rules**, `caches.default.put()/match()` silently ignores _all_ compatibility flags (including `cache_api_request_cf_overrides_cache_rules`) unless **`cache_api_compat_flags`** (default on compatibility date `>= 2025-04-19`) is also enabled. Workers pinned to older compatibility dates silently lose to Cache Rules.
3. **Late-2026 Cache Reserve & Smart Tiered Cache changes (Sep–Dec 2026):** Smart Tiered Cache gained Load Balancing pool coordination (Jan 2025) and Generic Tiered Cache fallback for Anycast-masked origins (Aug 2025). On **September 28, 2026**, Cache Reserve purge requests switched from marking objects for revalidation to **forcing a hard cache miss**. On **December 22, 2026**, standalone Cache Reserve storage pricing rose from **`$0.015` to `$0.0185 / GB-month`** (aligning with the R2 Standard storage pricing shift), while Enterprise Origin Range Requests raised the default cacheable file size from `5 GB` to **`200 GB`**.

For `launchpad` and `id`, **Workers KV Instant** is a natural fit for tiny, globally read, rarely mutated control-plane state (tenant routing maps, kill-switch feature flags, active JWKS sets) where sub-2ms p99 and 250ms propagation eliminate stale-edge windows—while **Classic Workers KV**, **R2 + Cache Reserve**, **D1**, **Durable Objects**, and **Valkey 9.2** remain strictly superior for write-heavy, large-payload, transactional, or relational workloads.

## 2. Workers KV (2025–2026): Classic Redesign vs. Workers KV Instant (Quicksilver v2)

### 2.1 Classic Workers KV 2025–2026 Platform Updates

- **Availability redesign (June–August 2025):** After the June 12, 2025 Workers KV incident, Cloudflare published its August 8, 2025 architecture redesign (_Redesigning Workers KV for increased availability and faster performance_), re-engineering KV's redundant backend storage layers to eliminate single points of failure and reduce tail read latency ([Cloudflare Workers KV Blog](https://blog.cloudflare.com/tag/cloudflare-workers-kv/)).
- **Bulk REST API granular errors:** Bulk writes now return an `unsuccessful` array identifying specific keys that failed to persist across all storage backends, enabling targeted retries rather than blind full-batch replays ([Workers KV Release Notes](https://developers.cloudflare.com/kv/platform/release-notes/)).
- **Analytics API migration:** The legacy KV Analytics REST API was shut down on **January 31, 2025**, replaced by the current KV Analytics API ([Workers KV Release Notes](https://developers.cloudflare.com/kv/platform/release-notes/)).
- **Event Subscriptions (April 2026):** Workers KV can emit structured account events (such as `cf.kv.namespace.created`) directly into Cloudflare Queues for push Workers or HTTP pull consumers, simplifying audit trails and automated provisioning in `fleet` ([Workers KV Event Subscriptions](https://developers.cloudflare.com/kv/platform/event-subscriptions/)).

### 2.2 Workers KV Instant (October 1, 2026 Private Beta)

Announced October 1, 2026, **Workers KV Instant** runs on **Quicksilver v2**, Cloudflare's globally replicated internal configuration store ([Workers KV Instant Announcement](https://blog.cloudflare.com/workers-kv-instant/)).

- **Latency & propagation:** Sub-2ms p99 reads globally (**100x faster p99** than Classic KV) with zero cold-read penalty, and **~250ms global replication** across Cloudflare's **300+ edge locations**—removing Classic KV's up-to-60-second eventual-consistency window.
- **Binding compatibility & 3 behavioral differences:** Uses the standard `get()`, `put()`, `list()`, and `delete()` Workers binding API, activated by setting `"mode": "instant"` at namespace creation. Three differences require code review before migrating:
  1. **Immutable mode:** `"mode": "instant"` is fixed at namespace creation and cannot be toggled on an existing Classic namespace.
  2. **No metadata support:** `put()` rejects metadata payloads and `getWithMetadata()` always returns `null` metadata.
  3. **Unpaginated `list()`:** `list()` returns every matching key in the namespace in a single call with no cursor pagination.
- **Hard namespace caps:** Maximum **1 MB total storage per namespace**, **10,000 key-value pairs**, and **300-byte keys**.

### 2.3 Classic KV vs. KV Instant Pricing & Limits Comparison

| Dimension                              | Classic Workers KV                            | Workers KV Instant (Quicksilver v2 Beta)         | Operational Implication                        |
| :------------------------------------- | :-------------------------------------------- | :----------------------------------------------- | :--------------------------------------------- |
| **Read latency (p99)**                 | Cold-read penalty; edge-cached hot keys       | **Sub-2ms p99** (100x faster p99, no cold reads) | Instant removes tail spikes on auth/routing    |
| **Global propagation**                 | Eventually consistent (up to ~60s)            | **~250ms** across 300+ edge locations            | Instant enables near-real-time kill switches   |
| **Reads (Class B)**                    | `$0.50 / million`                             | **`$0.20 / million`** (60% cheaper)              | Instant wins on high-QPS read-only fan-out     |
| **Writes / Deletes / Lists (Class A)** | `$5.00 / million`                             | **`$0.10 / operation`**                          | 20,000x pricier per write; never use for churn |
| **Storage**                            | `$0.50 / GB-month`                            | **`$100 / MB-month`**                            | Cap tightly; pack compact JSON/binary values   |
| **Namespace limits**                   | Large multi-GB namespaces, paginated `list()` | **1 MB total**, **10,000 keys**, **300 B key**   | Partition by control-plane domain, not tenants |
| **Metadata**                           | Supported (`getWithMetadata`)                 | **Not supported** (`null` / rejected)            | Encode flags/versions inside the value payload |

**Cost break-even check for `launchpad` / `id`:** Suppose a `launchpad` edge router serves **500 million reads/month** of a **200 KB** tenant-routing & feature-flag map updated **100 times/month**:

- **Workers KV Instant:** `500 * $0.20 = $100.00` (reads) + `100 * $0.10 = $10.00` (writes) + `0.2 * $100 = $20.00` (storage) = **`$130.00 / month`**, with sub-2ms p99 reads and 250ms global rollout.
- **Classic Workers KV:** `500 * $0.50 = $250.00` (reads) + negligible writes/storage = **`~$250.00 / month`**, with 60s propagation lag and cold-read spikes.
- Conversely, if writes climb to **10,000/month** (e.g., per-user session writes), KV Instant write costs explode to **`$1,000 / month`** (`10,000 * $0.10`), making Instant strictly unsuitable for mutable user/session data.

## 3. Cache API, Smart Tiered Cache & Cache Reserve (2025–2026)

### 3.1 Workers vs. Cache Rules Precedence & the Compat-Flag Trap

Cloudflare documents the effective precedence order as **Workers script settings > Cache Rules > Page Rules**, but enforcement depends on compatibility flags ([Workers & Cache Rules Interaction](https://developers.cloudflare.com/cache/interaction-cloudflare-products/workers-cache-rules/), [Cache Changelog](https://developers.cloudflare.com/cache/changelog/)):

- **`request_cf_overrides_cache_rules`** (added April 4, 2025): Required for `fetch(req, { cf: { cacheTtl, cacheEverything, ... } })` to override matching Cache Rules.
- **`cache_api_request_cf_overrides_cache_rules`** (default on compatibility date `>= 2025-05-19`): Required for `caches.default.put()` / `caches.default.match()` requests carrying `cf` options to override Cache Rules.
- **`cache_api_compat_flags`** (default on compatibility date `>= 2025-04-19`): **Critical gotcha.** Without `cache_api_compat_flags` enabled, the Cache API silently ignores _every_ compatibility flag—even if `cache_api_request_cf_overrides_cache_rules` is explicitly listed in `compatibility_flags`. In that state, Cache Rules silently override Worker-supplied TTLs and cache keys with no runtime error.

**Actionable rule for `launchpad` Workers:** Pin `compatibility_date >= "2025-05-19"` across all Workers touching `fetch(..., { cf })` or `caches.default`, or explicitly enable both `cache_api_compat_flags` and `cache_api_request_cf_overrides_cache_rules` together.

### 3.2 Smart Tiered Cache & Cache Reserve (2025–2026 Changes)

- **Smart Tiered Cache + Load Balancing pools (January 8, 2025):** Smart Tiered Cache now integrates directly with Load Balancing pools, electing a single optimal Upper Tier cache shared across all origins in a pool rather than fragmenting upper-tier fill traffic per origin ([Cache Changelog](https://developers.cloudflare.com/cache/changelog/)).
- **Anycast-masked origin fallback (August 29, 2025):** When an origin sits behind an Anycast IP that prevents Smart Tiered Cache from selecting a single closest upper tier, Cloudflare now falls back to **Generic Tiered Cache** instead of degrading to un-tiered direct origin fetches ([Cache Changelog](https://developers.cloudflare.com/cache/changelog/)).
- **Cache Reserve hard-miss purge semantics (September 28, 2026):** Purge requests by tag, hostname, prefix, or purge-everything now **force a hard cache miss** for Cache Reserve objects rather than merely marking them for conditional revalidation (`If-None-Match` / `If-Modified-Since`). Origin services behind Cache Reserve must be sized for full body re-fetches after broad tag/prefix purges—not just `304 Not Modified` responses ([Cache Changelog](https://developers.cloudflare.com/cache/changelog/)).
- **Cache Reserve pricing & 200 GB Enterprise ceiling (December 22, 2026):** Standalone Cache Reserve storage increased from **`$0.015` to `$0.0185 / GB-month`** (mirroring R2 Standard's pricing shift; `100 GB` stored for 30 days rises from `$1.50` to `$1.85`), while Enterprise Origin Range Requests raised the default cacheable file size from `5 GB` to **`200 GB`** without requiring a manual limit ticket ([Cache Changelog](https://developers.cloudflare.com/cache/changelog/)).

## 4. Storage & Caching Selection Matrix for `launchpad`, `id`, and `fleet`

| Workload Pattern                                                                                  | Recommended Primitive                                | Why It Wins                                                                | Avoid / Watch Out                                                                      |
| :------------------------------------------------------------------------------------------------ | :--------------------------------------------------- | :------------------------------------------------------------------------- | :------------------------------------------------------------------------------------- |
| **Global feature flags, tenant route tables, active JWKS (`< 1 MB`, rare writes, high QPS)**      | **Workers KV Instant**                               | Sub-2ms p99, 250ms global propagation, `$0.20/M` reads                     | Never write per-user/per-request (`$0.10/op`); no metadata                             |
| **Large read-heavy config blobs / static SSR fragments (`> 1 MB`, tolerance for ~60s staleness)** | **Classic Workers KV**                               | `$0.50/GB-month`, `$5/M` writes, metadata & paginated `list()`             | Account for cold-read tail latency & 60s eventual consistency                          |
| **HTTP responses, immutable assets, Nix narinfo / cacheable origin responses**                    | **Cache API + Smart Tiered Cache (+ Cache Reserve)** | Zero per-GB KV cost; pool-aware upper tier; `$0.0185/GB-month` reserve     | Pin `compatibility_date >= 2025-05-19`; expect hard misses on Sep 2026+ Reserve purges |
| **Immutable large objects, Nix binary cache `.nar` blobs, Iceberg tables**                        | **Cloudflare R2**                                    | Zero egress, local uploads, 100 Gbps tier, Data Catalog                    | Compare Cache Reserve `$0.0185/GB-month` vs. direct R2 + Smart Tiered Cache            |
| **Strongly consistent per-tenant / per-room state & counters**                                    | **Durable Objects (SQLite)**                         | Single-threaded serializability, co-located SQLite storage                 | Single-location writer; pair with KV Instant for global read-only config               |
| **Relational SQL with global read replicas & sequential consistency**                             | **Cloudflare D1 (Sessions API) / Turso**             | SQL joins, indexes, bookmark-based read-your-writes                        | Higher read latency than KV Instant for tiny hot routing tables                        |
| **High-churn mutable cache, rate-limit counters, pub/sub, sorted sets in `fleet` clusters**       | **Valkey 9.2**                                       | Sub-ms in-cluster mutations, zero per-op cloud write fees, forkless BGSAVE | Self-managed cluster topology; keep edge read-only projections in KV/Cache             |

## 5. Architecture Guidance for `launchpad`, `id`, and `fleet`

1. **`id` (JWKS & Revocation Bloom/Prefix Lists):** Store the compact active JWKS document and short emergency revocation list (`< 100 KB` total) in a dedicated **Workers KV Instant** namespace so key rotation and emergency revocations propagate across all 300+ edge POPs in ~250ms without cold-read latency spikes. Keep full session tables in D1/PostgreSQL or Valkey.
2. **`launchpad` (Edge Routing & Worker Cache Control):**
   - Audit every `wrangler.toml` / `wrangler.jsonc` in `launchpad` to ensure `compatibility_date >= "2025-05-19"` so `cache_api_compat_flags` and `cache_api_request_cf_overrides_cache_rules` are active by default.
   - Use **Smart Tiered Cache** (benefiting from Jan 2025 LB pool coordination and Aug 2025 Generic Tiered Cache fallback) in front of `launchpad` origins, and reserve **Cache Reserve** strictly for high-re-fetch-cost origin assets where the `$0.0185 / GB-month` storage fee beats origin egress and where broad purges will not stampede the origin under post-Sep 2026 hard-miss semantics.
3. **`fleet` (Provisioning & Artifact Delivery):**
   - Subscribe a `fleet` audit Queue to **Workers KV Event Subscriptions** (Apr 2026) to track namespace lifecycle events alongside R2 event notifications.
   - For high-churn mutable caches and rate limiters inside `fleet`, keep **Valkey 9.2** in-cluster rather than paying `$0.10/op` on KV Instant or fighting Classic KV's 60s consistency window.

## 6. Related Catalog Entries

- [Cloudflare R2 (2025–2027): Pricing Shift, 100 Gbps Bandwidth, Local Uploads, Data Catalog & Nix Cache Economics](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
- [Cloudflare Durable Objects (SQLite) & R2 Iceberg (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [Cloudflare Workers VPC, Hyperdrive & D1 Sessions Consistency (2026)](./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md)
- [Cloudflare Queues (2025–2026): Pull Consumers, 5k msg/s, Jurisdictions, 64 KB Chunk Pricing & R2 Events vs. NATS JetStream and Kafka](./cloudflare-queues-2025-2026-pull-consumers-5k-mps-jurisdictions-64kb-chunk-pricing-and-r2-events-vs-nats-jetstream-and-kafka-for-fleet-and-launchpad-2026.md)
- [Turso, Limbo (Rust SQLite) & Cloudflare D1 Read Replication (2026)](./turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026.md)
- [Valkey 8.1 to 9.2.2 (2025–2026): Forkless BGSAVE, Compressed Replication, B-tree ZSETs, ACL Roles & Sentinel CVEs](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md)

## 7. Primary Sources

- [Workers KV Instant — Powered by Quicksilver v2 (Cloudflare Blog, Oct 1, 2026)](https://blog.cloudflare.com/workers-kv-instant/)
- [Cloudflare Workers KV Engineering Tag (Aug 2025 Backend Redesign & Releases)](https://blog.cloudflare.com/tag/cloudflare-workers-kv/)
- [Cloudflare Workers KV Platform Release Notes](https://developers.cloudflare.com/kv/platform/release-notes/)
- [Cloudflare Workers KV Event Subscriptions](https://developers.cloudflare.com/kv/platform/event-subscriptions/)
- [Cloudflare Cache Changelog (2025–2026)](https://developers.cloudflare.com/cache/changelog/)
- [Cloudflare Workers & Cache Rules Interaction Guide](https://developers.cloudflare.com/cache/interaction-cloudflare-products/workers-cache-rules/)
