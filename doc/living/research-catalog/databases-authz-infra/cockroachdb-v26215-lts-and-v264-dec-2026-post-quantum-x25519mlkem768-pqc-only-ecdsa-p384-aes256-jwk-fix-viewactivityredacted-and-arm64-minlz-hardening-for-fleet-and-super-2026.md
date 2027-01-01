# CockroachDB v26.2.15 LTS & v26.4 (Dec 2026): Post-Quantum Hybrid TLS (`X25519MLKEM768` / `pqc-only`), `ecdsa-p384` & AES-256 JWK Hardening, `VIEWACTIVITYREDACTED` Leak Fixes, and ARM64 MinLZ Integrity for `fleet`, `super`, and `talos`

- **Last Verified**: 2026-12-30
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`developing-today/code`)
- **Primary Sources**:
  - [Cockroach Labs: Preparing for the Post-Quantum Transition in CockroachDB (Dec 9, 2026)](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/)
  - [CockroachDB v26.2 LTS Release Notes (`v26.2.0` through `v26.2.15`, Dec 16, 2026)](https://docs.cockroachlabs.com/docs/releases/v26.2)
- **Related Catalog Notes**:
  - [CockroachDB & Pebble Sep 2026 Closed-Source Repo Transition, v26.2.15 LTS / v26.4.3, and Exit-Path Audit](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md)
  - [CockroachDB 26.4 Skip-Level Upgrades, Custom RPC, and RLS/SAN Hardening](./cockroachdb-264-skip-level-upgrades-custom-rpc-and-rls-san-hardening-2026.md)
  - [CockroachDB 26.2 LTS, 26.4 GA, and Spanner Omni 2026 Refresh](./cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md)
  - [CockroachDB 25.2/25.4 LTS & 26.1: C-SPANN Vector Index, Go 1.25 FIPS 140-3, and Multi-Family Isolation Fixes](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
  - [Spanner Graph Algorithms, Data Boost GQL, and CockroachDB Dec 2026 LTS Refresh](./spanner-graph-algorithms-data-boost-gql-and-cockroachdb-dec-2026-lts-refresh-2026.md)
  - [Talos Linux 1.15 Post-Quantum CA, P-384/ML-DSA, and CIS v2 Refresh](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md)
  - [Cloudflare Tunnel `cloudflared` 2026.12.2 ML-DSA-44 Post-Quantum & Talos Ingress](./cloudflare-tunnel-cloudflared-2026-12-2-ml-dsa-44-post-quantum-url-normalization-access-for-infrastructure-and-k8s-talos-ingress-for-fleet-and-homelab-2026.md)
  - [SpiceDB 1.57.2 & 1.58.0 (Dec 2026): GHSA-4342 Cache-Collision Signal, Query Planner & PG/CRDB Hardening](./spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026.md)

## Executive Summary

Following the **December 2, 2026 NSA post-quantum advisory** (_Immediate Actions to Push Toward Post-Quantum_) and the accompanying joint ONCD/NSA/CISA guidance referencing IETF **RFC 10024** hybrid key exchange, Cockroach Labs published its [Post-Quantum Transition Guide (Dec 9, 2026)](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/) and shipped [**CockroachDB v26.2.15 LTS** on December 16, 2026](https://docs.cockroachlabs.com/docs/releases/v26.2).

For `developing-today/code` infrastructure (`fleet`, `super`, `id` SpiceDB datastore backends, and `talos` clusters), `v26.2.15` is not a routine maintenance patch. It combines four high-impact operational changes:

1. **Enforceable Post-Quantum Hybrid TLS**: `--tls-key-exchange-groups=pqc-only` enforces `X25519MLKEM768` across SQL, RPC, and DB Console endpoints, paired with new handshake telemetry (`security.tls.handshakes.{sql,rpc,http}` and `SESSIONS` `TLSKeyExchangeGroup`) to detect silent classical fallback.
2. **Cryptographic Default Uplifts & AES-192 JWK Bug Fix**: `cockroach cert create-*` now supports `--key-type=ecdsa-p384` and defaults to **RSA-3072** (up from 2048); `cockroach gen encryption-key` defaults to **AES-256** (up from 128) and fixes a `--version=2 --size=256` JWK metadata bug that silently misclassified 256-bit keys as `AES-192-CTR-V2` (24-byte data keys).
3. **Observability & Multi-Tenant Redaction Hardening**: Closes multiple `VIEWACTIVITYREDACTED` information leaks across session queries, bound placeholders, retry reasons, contention status endpoints, statement errors, and `debug zip --redact`, while enforcing bounded inbound TLS handshake timeouts (`30s` gRPC / `10s` DRPC).
4. **ARM64 Data Integrity & Multi-Family Correctness (`v26.2.11`–`v26.2.15`)**: Consolidates critical fixes from late-2026 LTS point releases—most notably the **silent MinLZ corruption fix on `arm64`/`s390x`** (`v26.2.11`), multi-column-family index corruption under `READ COMMITTED`/`REPEATABLE READ` (`v26.2.12`), 3-region `SURVIVE REGION FAILURE` zone-config validation (`v26.2.15`), and `CREATE UNIQUE INDEX` / `SELECT DISTINCT` duplicate-row prevention (`v26.2.15`).

## 1. Post-Quantum Hybrid Key Exchange & Strict Enforcement Matrix

CockroachDB's hybrid key-exchange posture tracks Go's standard library TLS 1.3 ML-KEM support (`Go 1.25` in `v26.2 LTS`, `Go 1.26` in `v26.4 GA`), as documented in [Preparing for the Post-Quantum Transition in CockroachDB](https://www.cockroachlabs.com/blog/post-quantum-cockroachdb/) and [v26.2.15 Release Notes](https://docs.cockroachlabs.com/docs/releases/v26.2):

| Release Line                     | PQ Status                            | Go Runtime | Supported Hybrid Groups                                                                                 | Strict FIPS (`GODEBUG=fips140=only`)                                                           |
| -------------------------------- | ------------------------------------ | ---------- | ------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| **Pre-v26.2**                    | Classical only                       | Pre-1.25   | None                                                                                                    | Classical only                                                                                 |
| **v26.2 LTS (through v26.2.15)** | Preview (identical PQ code to v26.4) | Go 1.25    | `X25519MLKEM768`                                                                                        | FIPS-ready builds negotiate hybrid; strict `fips140=only` requires `v26.4`                     |
| **v26.4 GA**                     | General Availability                 | Go 1.26    | `X25519MLKEM768` (default & node-to-node), `SecP256r1MLKEM768`, `SecP384r1MLKEM1024` (client-requested) | Supported; clients offering only `X25519` are refused (must offer `P-256`, `P-384`, or hybrid) |

### Enforcing `pqc-only` and Catching Silent Classical Fallback

By default, clients that do not advertise ML-KEM or that negotiate TLS 1.2 fall back to classical key exchange **silently**. In `v26.2.15`:

- **Enforcement flag**: Passing `--tls-key-exchange-groups=pqc-only` to `cockroach start` or `cockroach start-single-node` restricts **inbound** SQL, inter-node RPC, and DB Console connections to `X25519MLKEM768` over TLS 1.3, actively rejecting classical-only clients. Note that this flag does **not** govern outbound connections (external cloud storage, changefeed sinks, or external IdPs).
- **Telemetry before cutover**: Before enabling `pqc-only` in `fleet` or `super`, monitor the new Prometheus metrics `security.tls.handshakes.sql`, `security.tls.handshakes.rpc`, and `security.tls.handshakes.http` (labeled by negotiated key-exchange group and TLS version) alongside the `TLSKeyExchangeGroup` field added to `client_connection_start` events on the `SESSIONS` logging channel.
- **Direct client verification**: For `libpq`/OpenSSL clients, verify end-to-end negotiation with:
  ```bash
  openssl s_client -starttls postgres -connect <host>:26257
  ```
  and confirm `Negotiated TLS1.3 group: X25519MLKEM768`. Because Go, Java, and Node.js drivers use their own TLS stacks rather than system OpenSSL, each client runtime (and any L4/L7 load balancer or ingress proxy in front of port `26257`, which may mishandle larger PQ ClientHello packets) must be verified independently.

## 2. Certificate Key Types (`ecdsa-p384`), RSA-3072, and AES-256 JWK Fix

Aligned with the NSA Dec 2, 2026 recommendation to inventory non-P-384/P-521 curves (`P-256`, `X25519`, `Ed25519`) and adopt `RSA-3072` or `P-384` roots:

- **`ecdsa-p384` certificates**: `cockroach cert create-*` and `mt cert` in `v26.2.15` accept `--key-type=ecdsa-p384`, providing faster TLS handshake signing than RSA-3072. Non-RSA leaf certificates omit the legacy `key encipherment` key usage, and a single CA can issue mixed RSA and ECDSA certificates during rolling node/client rotation—aligning cleanly with [Talos Linux 1.15 P-384/ML-DSA CA posture](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md).
- **Stronger defaults**: `cockroach cert create-*` and `cockroach demo` now default to **RSA-3072** (previously RSA-2048); `cockroach gen encryption-key` now defaults to **AES-256** (previously AES-128 for Self-Hosted Enterprise; CockroachDB Cloud already defaulted to AES-256). Rotating an active key with `cockroach gen encryption-key --size 256` protects new data immediately and re-encrypts existing data gradually via compaction.
- **AES-192 JWK misclassification bug fix**: Prior releases had a defect in `cockroach gen encryption-key --version=2 --size=256` that wrote an incorrect JWK algorithm string, causing CockroachDB to treat the key as `AES-192-CTR-V2` (generating 24-byte data keys instead of 32-byte AES-256 data keys). Upgrading to `v26.2.15` automatically corrects the algorithm metadata on load and rotates the affected data key on the next node startup.

## 3. Inbound Handshake Timeouts & `VIEWACTIVITYREDACTED` Leak Remediation

`v26.2.15` closes two classes of operational and multi-tenant security exposure:

- **Bounded inbound TLS handshakes**:
  - Inbound gRPC TLS handshakes now enforce a `30s` timeout via `COCKROACH_RPC_SERVER_CONNECTION_TIMEOUT` (replacing the implicit `120s` wait that allowed stalled clients to hold sockets open).
  - Inbound DRPC handshakes and connections configured with `--tls-cipher-suites` enforce a `10s` timeout via `COCKROACH_TLS_HANDSHAKE_TIMEOUT`.
  - HTTP cipher-suite mismatches are now rejected during the TLS handshake rather than later in request handling.
- **`VIEWACTIVITYREDACTED` redaction fixes**: Users granted `VIEWACTIVITYREDACTED` (without full `VIEWACTIVITY`) previously risked seeing unredacted query text or sensitive literals across multiple diagnostic paths. `v26.2.15` enforces redaction on:
  - Session query text and bound placeholder values.
  - `last_retry_reason` (introducing `last_retry_reason_redactable` for safe diagnostics).
  - Contention key payloads on `/_status/transactioncontentionevents`, `/_status/contention_events`, and `/_status/local_contention_events`.
  - Statement error text on `/_status/statements`.
  - `partialPredicate` expressions emitted by `cockroach debug zip --redact`.

## 4. Late-2026 LTS Correctness & Integrity Rollup (`v26.2.7`–`v26.2.15`)

Any `developing-today/code` cluster pinned to an earlier `v26.2.x` patch (especially ARM64 homelab/Talos nodes or SpiceDB datastores) inherits several critical correctness fixes when jumping directly to `v26.2.15`:

| LTS Patch    | Date       | Critical Fix / Behavioral Change                                                                                                                                                                                                                                                                                                                                                                                                                                               | Relevance to `fleet` / `super` / `talos`                                                             |
| ------------ | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| **v26.2.7**  | 2026-09-18 | Entered LTS; mandatory SAN identity-map binding.                                                                                                                                                                                                                                                                                                                                                                                                                               | Prevents certificate CN/SAN ambiguity across `fleet` service accounts.                               |
| **v26.2.9**  | 2026-10-21 | Distrusted 8 compromised eMudhra intermediate CAs (`CVE-2026-111943`).                                                                                                                                                                                                                                                                                                                                                                                                         | Hardens outbound TLS trust store for cloud backups/changefeeds.                                      |
| **v26.2.11** | 2026-11-04 | Fixed **silent MinLZ data corruption on `arm64`/`s390x`** (affecting default store & backup compression); added `server.consistency_check.value_checksum_verification.enabled` (`queue.consistency.value_checksum_failures`).                                                                                                                                                                                                                                                  | **Mandatory** for ARM64 Talos/homelab nodes; run value-checksum verification after upgrading.        |
| **v26.2.12** | 2026-11-18 | Fixed primary & secondary index corruption under `READ COMMITTED` / `REPEATABLE READ` on multi-column-family tables; required admin for `LEAKPROOF` UDFs; added `kv.split.max_key_size` (`1 MiB` default); flagged `v26.4` default-on external-I/O privileges (`EXTERNALIOIMPLICITACCESS`, `USAGE`).                                                                                                                                                                           | Protects SpiceDB / multi-family schemas; prepares IAM grants ahead of `v26.4`.                       |
| **v26.2.15** | 2026-12-16 | Fixed 3-region `SURVIVE REGION FAILURE` zone-config bug (required 2 voters in secondary region while allowing only 1 replica); fixed `SELECT DISTINCT` duplicate rows during `CREATE UNIQUE INDEX` on `REGIONAL BY ROW`/hash-sharded tables (present since `v21.1`/`v22.1`); fixed `statement_timeout`/`transaction_timeout` hangs on txn-record quorum loss; fixed GiB-scale stats memory leak on virtual computed columns; fixed `IMPORT` secondary-index buffer mis-sizing. | Eliminates silent unique-index anomalies, timeout hangs during quorum loss, and virtual-column OOMs. |

## 5. Actionable Recommendations for `developing-today/code`

1. **Upgrade Self-Hosted & Homelab ARM64 Nodes to `v26.2.15` Immediately**: Because `v26.2.11` fixed silent MinLZ corruption on `arm64` (default storage and backup compression), any ARM64 node running `< v26.2.11` should be upgraded to `v26.2.15`, followed by enabling `server.consistency_check.value_checksum_verification.enabled` and alerting on `queue.consistency.value_checksum_failures > 0`.
2. **Audit `security.tls.handshakes.*` Before Enabling `pqc-only`**: Roll out `v26.2.15` first in default hybrid mode, scrape `security.tls.handshakes.{sql,rpc,http}` across `fleet`, `super`, and SpiceDB clients (plus any Cloudflare Tunnel / ingress proxies), and flip `--tls-key-exchange-groups=pqc-only` only once classical-only handshakes drop to zero.
3. **Standardize on `ecdsa-p384` + AES-256 Encryption-at-Rest**: Issue new node/client certificates with `--key-type=ecdsa-p384` to match Talos 1.15's P-384 CA hierarchy and faster handshake latency; verify any existing `--version=2 --size=256` store keys complete their automatic JWK algorithm correction and rotation on the first `v26.2.15` restart.
4. **Harden Non-Admin Diagnostics & Pre-Stage `v26.4` External-I/O Grants**: Migrate read-only operator/telemetry roles to `VIEWACTIVITYREDACTED` now that contention/statement/placeholder leaks are closed, and audit backup/import service roles for explicit `EXTERNALIOIMPLICITACCESS` / `USAGE` grants before any `v26.4` skip-level upgrade.
5. **Re-Evaluate Long-Term Exit Path Alongside LTS Upgrades**: Pair `v26.2.15` security hardening with the governance constraints documented in the [Sep 2026 Closed-Source Repo Transition & Exit-Path Audit](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md) so `developing-today/code` workloads stay protected today without deepening proprietary lock-in.
