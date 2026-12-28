# AuthZed SpiceDB `v1.57.2` & `v1.58.0` (Dec 2026): `GHSA-4342-4fvm-jj66` Cache Collision, Signal-Driven Query Planner, Batched `LookupResources` & Postgres/CockroachDB Hardening for `fleet` and `id`

- **Slug**: `spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026`
- **Category**: Fine-Grained Authorization (ReBAC / Zanzibar), Security & Distributed Datastores
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Verified**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Tracking**: `Refs #20785`
- **Primary Upstream**: [`authzed/spicedb` Releases](https://github.com/authzed/spicedb/releases) (Apache-2.0; **`v1.57.2`** commit `81a7088` and **`v1.58.0`** commit `4ad8ea4`, both Dec 14, 2026)

## 1. Executive Summary

On **December 14, 2026**, AuthZed shipped two back-to-back SpiceDB releases—patch **`v1.57.2`** (`81a7088`) and feature release **`v1.58.0`** (`4ad8ea4`, which merges back `v1.57.2` in `#3576`)—raising the mandatory production floor for any Zanzibar-style ReBAC deployment in `fleet`, `super`, and `id` ([`authzed/spicedb` Releases](https://github.com/authzed/spicedb/releases)).

Four changes directly affect production correctness, security, and operational design:

1. **Critical Dispatch-Cache Authorization Bug (`GHSA-4342-4fvm-jj66`)**: Prior to `v1.57.2`/`v1.58.0`, a permission subtracting a parenthesized expression (such as `a - (b + c)`) computed its canonical cache key without negating the subtracted sub-expression, colliding in the dispatch cache with a differently-meaning permission over the same relations (such as `a & (b + c)`). With dispatch caching enabled, checking one permission could return the cached authorization grant of the other.
2. **Expired Sibling-Relation Enforcement (`GHSA-w278-32qg-48q5`)**: Hardens expiration handling so non-terminal sibling relations can no longer produce incorrect `Check` answers for a relationship whose expiration timestamp is already in the past.
3. **Signal-Driven Query Planner, Bounded Parallelism & Batched `LookupResources` (`v1.58.0`)**: Introduces reusable, typed planning signals and completion-aware execution observations (`#3444`, `#3445`, `#3456`–`#3459`), bounds parallel `Check` fan-out (`#3473`), adds batched streaming responses for `LookupResources` (`#3517`), isolates `LookupResources2` and `LookupResources3` cache entries (`#3554`), and exposes pluggable secondary dispatch strategies per query and for embedded Go consumers (`#3468`, `#3506`).
4. **TLS CA Hot-Reload, Supply-Chain CVEs & Datastore Floors (`v1.58.0`)**: Adds on-disk TLS CA rotation (`#3296`), remediates four dependency CVEs (`CVE-2026-111943`, `CVE-2026-97054`, `CVE-2026-116587`, `CVE-2026-128085`), drops PostgreSQL 14 from the test matrix (`#3486`), stops read-only SpiceDB nodes from writing Postgres heartbeat rows (`#3479`), fixes Postgres hot-standby strict-read guards (`#3543`) and Watch duplicate transaction delivery (`#3532`), and stops CockroachDB from forcing the subject-relation index on resource-ID filters (`#3566`).

## 2. Security Advisories & Hardening Matrix (`v1.57.2` → `v1.58.0`)

| Advisory / PR | Scope | Failure Mode Before Fix | Remediation & Upgrade Behavior |
| :--- | :--- | :--- | :--- |
| **`GHSA-4342-4fvm-jj66`** (`v1.57.2`, `v1.58.0`) | Dispatch cache canonical key for exclusions | `a - (b + c)` omitted negating the subtracted expression, sharing a dispatch cache entry with `a & (b + c)` and allowing cross-permission grant/deny bleed | Canonical key fixed; legacy stored keys computed by earlier versions are ignored automatically (equivalent permissions resume sharing cache entries once their definition is next updated) |
| **`GHSA-w278-32qg-48q5`** (`v1.57.1`, `v1.57.2`, `v1.58.0`) | Expiring relationships | Non-terminal sibling relations could return incorrect `Check` responses for already-expired relationships | Expiration check enforced across non-terminal sibling branches |
| **`CVE-2026-111943` / `CVE-2026-97054`** (`#3424`, `#3507`) | Container base images & `grpc_health_probe` | Vulnerable probe binary / base image packages | Upgraded `grpc_health_probe` to `v0.4.63` and refreshed base images |
| **`CVE-2026-116587`** (`#3437`) | `go-jose` | Dependency vulnerability in JOSE handling | Upgraded `go-jose` to `v4.1.6` |
| **`CVE-2026-128085`** (`#3496`) | OpenTelemetry | Dependency vulnerability in OTel SDK | Upgraded OpenTelemetry to `v1.47.0`; also added `--otel-ignore-remote-sampling` (`#3452`) |
| **Input & Clock Validation** (`#3482`, `#3555`) | Tuple parser & HLC datastore revisions | Unanchored subject ID regex accepted malformed IDs; out-of-range HLC logical clocks could corrupt or leak state | Anchored subject ID validation and strict rejection of out-of-range HLC logical clocks |
| **TLS & Cache Hygiene** (`#3296`, `#3421`, `#3432`) | mTLS CA rotation, wildcard & dispatch caches | Rotating CAs required restarts; Otter cache read-extension kept stale dispatch entries alive | Hot-reloads TLS CAs when rotated on disk; qualifies wildcard cache keys by definition; restores fixed-TTL expiration after write |

Source: [`authzed/spicedb` Releases](https://github.com/authzed/spicedb/releases).

## 3. Query Planner, Dispatch & Embedded Runtime Evolution (`v1.58.0`)

Building on the experimental query planner and `pkg/embedded` library introduced in `v1.53.0`–`v1.56.0`, `v1.58.0` shifts query execution from static heuristics toward **signal-driven planning**:

- **Signal-Driven Planning Pipeline (`#3396`, `#3444`, `#3445`, `#3456`–`#3459`, `#3515`)**: Separates optimizer passes with semantic property tests and a schema variant generator, introduces reusable context and execution planning signals that produce typed recommendations, records completion-aware execution observations, and wires those signals directly into `Check` evaluation alongside a matched-work performance baseline (`#3387`).
- **Bounded Parallel `Check` & Read-Pool Deadlock Prevention (`#3434`, `#3473`)**: Caps parallel fan-out during `Check` evaluation and prevents read-pool deadlocks caused by nested connection acquisition under deep graph traversals.
- **Batched Streaming `LookupResources` & Cursor/Cache Safety (`#3435`, `#3509`, `#3517`, `#3522`, `#3554`)**:
  - Adds batched streaming responses for `LookupResources` (`#3517`), reducing per-result gRPC framing overhead on wide resource lists.
  - Locks `LookupResources` pagination cursors to the dispatcher that produced them (`#3435`), gives every `LookupResources3` producer its own caveat runner (`#3509`), stops `LookupResources2` and `LookupResources3` dispatches from sharing cache entries (`#3554`), and fixes a `LookupSubjects` slice-sharing bug (`#3522`).
- **Pluggable Secondary Dispatch for Embedded SpiceDB (`#3468`, `#3506`, `#3508`)**: Applications embedding SpiceDB in-process via `pkg/embedded` can now register custom secondary dispatch strategies per query (and SpiceDB no longer swallows panics from external strategies, making fault boundaries explicit).
- **Graceful gRPC Lifecycle (`#3499`, `#3541`)**: Adds `--grpc-max-conn-age-grace` (complementing `v1.57.0`'s `--grpc-shutdown-drain-delay`) and treats a stop signal before `Serve` as a clean gRPC shutdown—essential for zero-drop rolling upgrades behind Envoy Gateway or Cilium on Talos Kubernetes.

## 4. Datastore & Schema Reliability (`PostgreSQL`, `CockroachDB`, `Watch` & `Wasm`)

| Subsystem | Key `v1.58.0` Changes | Operational Impact |
| :--- | :--- | :--- |
| **PostgreSQL** | Drops PostgreSQL 14 from test matrix (`#3486`); stops read-only SpiceDB from writing heartbeat rows (`#3479`); fixes strict read guard on hot standbys (`#3543`); fixes Watch duplicate transaction delivery when a short write commits during a longer transaction (`#3532`); shrinks `WriteSchema` validation window (`#3528`); fixes GC failure when no tx is older than window (`#3493`); fixes watch/pool regressions (`#3579`) | Enables true read-only standby pods on CloudNativePG (`PG >= 15`, ideally PG 18) without spurious write errors or duplicate Watch events |
| **CockroachDB** | Derives GC window from `SHOW ZONE CONFIGURATION FROM TABLE relation_tuple` (`#3423`); stops forcing subject-relation index for resource ID filters (`#3566`) | Eliminates false stale-revision rejections and avoids bad index forcing on resource-filtered lookups |
| **Schema & Watch** | Avoids full schema reads on `at_least_as_fresh` requests carrying write ZedTokens (`#3495`); releases watch buffer bytes once changes are sent (`#3501`); emits schema Watch events from unified stored schema in read-new modes (`#3513`); fixes `schemahash` boundary & snapshot visibility (`#3510`, `#3536`); fixes `fs.FS` slash paths for composable schema imports (`#3529`); fixes `isSubtreeOf` caveat map comparison (`#3512`) | Lowers tail latency on write-followed-by-check flows (ZedToken fast path), cuts Watch heap retention, and stabilizes unified schema migration (`--experimental-schema-mode=read-new-write-new`) |
| **Cross-Platform / Wasm** | Continues publishing `development.wasm` (`78.4 MB` in `v1.58.0`) alongside Linux/macOS `amd64`/`arm64` binaries (`apk`, `deb`, `rpm`, `tar.gz`) | `development.wasm` remains a dev/playground artifact—too large (`78.4 MB`) for browser or mobile client bundles in `id`; keep SpiceDB server-side (`fleet`) or embedded in Go control planes |

## 5. Concrete Relevance & Upgrade Checklist for `developing-today/code`

1. **Enforce `v1.58.0` (or minimum `v1.57.2`) as the SpiceDB Floor for `fleet` and `super`**: Any schema using exclusion permissions with grouped expressions (`a - (b + c)`) or expiring relationships is exposed to `GHSA-4342-4fvm-jj66` and `GHSA-w278-32qg-48q5` on `v1.57.1` and earlier. Upgrade directly to **`v1.58.0`** to pick up both advisories, the four dependency CVE fixes, and `development.wasm` / binary parity.
2. **CloudNativePG on Talos Linux (`homelab` / `fleet`)**: Because `v1.58.0` drops PostgreSQL 14 testing (`#3486`) while fixing read-only heartbeat writes (`#3479`) and hot-standby strict read guards (`#3543`), pair SpiceDB `v1.58.0` with CloudNativePG on **PostgreSQL 17/18** and enable read-only SpiceDB replicas targeting CNPG `-ro` services for low-latency check scaling.
3. **SPIFFE/cert-manager mTLS Rotation Without Pod Restarts**: Use `#3296` (on-disk TLS CA hot-reload) together with `cert-manager` / SPIRE short-lived CAs on Talos so CA bundle rotations no longer force rolling SpiceDB restarts, and set `--grpc-max-conn-age-grace` (`#3499`) alongside `--grpc-shutdown-drain-delay` behind Envoy Gateway / Cilium Gateway API.
4. **Wasm & Android Boundary for `id`**: At `78.4 MB`, `development.wasm` confirms SpiceDB is not an offline/mobile client engine for `id`; pair `fleet`'s SpiceDB PDP (exposed via OpenID AuthZEN or gRPC) with local capability verification (UCAN / Meadowcap / Cedarling Wasm) on Android and browser clients.

## 6. Related Research Catalog Entries

- [`zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md`](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
- [`spicedb-v146-to-v156-2025-2026-composable-schemas-unified-storage-distributed-query-planner-operator-v127-and-materialize-ga-2026.md`](./spicedb-v146-to-v156-2025-2026-composable-schemas-unified-storage-distributed-query-planner-operator-v127-and-materialize-ga-2026.md)
- [`spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md`](./spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md)
- [`authzed-spicedb-materialize-and-openfga-authzen-2026-refresh.md`](./authzed-spicedb-materialize-and-openfga-authzen-2026-refresh.md)
- [`openid-authzen-10-final-2026-pep-pdp-wire-api-discovery-batch-search-openfga-cerbos-keycloak-268-spicedb-gaps-and-agentic-iam-for-fleet-and-id-2026.md`](./openid-authzen-10-final-2026-pep-pdp-wire-api-discovery-batch-search-openfga-cerbos-keycloak-268-spicedb-gaps-and-agentic-iam-for-fleet-and-id-2026.md)
- [`cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md`](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md)
