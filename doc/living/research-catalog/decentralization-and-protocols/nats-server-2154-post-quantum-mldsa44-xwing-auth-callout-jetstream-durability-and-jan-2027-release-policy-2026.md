# NATS Server v2.15.4 (December 2026): Post-Quantum ML-DSA-44 NKeys & X-Wing Auth Callouts, JetStream Durability Hardening, and the January 2027 N-Only Patch Policy

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Status**: Living Research Entry (Audited 2026-12-25)
- **Target Releases**: `nats-server v2.15.4` & `v2.14.11` (released December 15, 2026; Go `1.27.5`, `jwt/v2 v2.9.1`, `nkeys v0.5.1`)
- **Primary Sources**:
  - [GitHub Releases: `nats-io/nats-server` (`v2.15.4`, `v2.14.11`, `v2.15.3`)](https://github.com/nats-io/nats-server/releases)
  - [Synadia Blog: Keeping Your NATS System Secure with Post-Quantum Cryptography (Derek Collison, 2026-12-04)](https://www.synadia.com/blog/keeping-your-nats-system-secure-with-post-quantum-cryptography)
  - [NATS Blog: Upcoming Changes to NATS Server Release Process (Andrew Connolly, 2026-12-15)](https://nats.io/blog/)
- **Related Research**:
  - [NATS Server 2.14 to 2.15 Refresh: Fast Batch Publish, Server Scheduling, Leafnode Reload & PQ ML-DSA](./nats-server-214-to-215-2026-refresh-fast-batch-publish-server-scheduling-leafnode-reload-safe-stream-moves-and-pq-mldsa-2026.md)
  - [NATS 2.12 EOL, 2.15.3 WebSocket CVEs & JetStream Hardening](./nats-212-eol-2153-websocket-cves-and-jetstream-hardening-2026.md)
  - [NATS CNCF Graduation (Nov 2026), JetStream 2.12 Atomic Batch, CRDT Counters & Leafnode CVEs](./nats-cncf-graduation-nov-2026-jetstream-212-atomic-batch-crdt-counters-and-websocket-leafnode-cves-2026.md)
  - [`async-nats` 0.45 to 0.53, `orbit.rs` Feature Unification & 2027 NATS Release Policy](./async-nats-045-to-053-orbit-rs-cargo-feature-unification-and-2027-nats-release-policy-for-fleet-and-super-2026.md)
  - [Iroh 1.5 to 1.7: Post-Quantum X25519MLKEM768, Relay v3 & `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)

---

## Executive Summary

Released on **December 15, 2026**, **`nats-server v2.15.4`** is a watershed security and reliability release for NATS deployments across **`fleet`**, **`super`**, and **`id`**:

1. **Proactive Post-Quantum Cryptography (`#9004`, `v2.15.4` Only)**: Following Synadia's December 4, 2026 advisory on potential elliptic-curve / Ed25519 risk, `v2.15.4` ships full **ML-DSA-44** (NIST FIPS 204, security level 2) signing support for operator, account, and user JWTs, ML-DSA NKey authentication for clients and leafnodes, and **X-Wing** hybrid post-quantum encryption + ML-DSA signatures for auth callouts. Accounts preserve their existing identities via cryptographically verifiable aliasing during dual-key rollout (`allowed_algorithms`, `/varz` `key_algorithms`, `/idz` `alt_ids`). Companion `v2.14.11` carries the non-PQC fixes only—PQC requires `2.15.4+`.
2. **JetStream Power-Loss & Raft Quorum Hardening**: `sync_always` now fsyncs newly created directories and message blocks so directory entries survive power loss (`#8887`); remote account usage and consumer config updates no longer stall route traffic on the JetStream lock (eliminating a cause of Raft quorum loss, `#8972`); consumer lookups no longer block on stream storage ops (`#8939`); and R1 atomic batches no longer partially commit on account limit hits (`#8907`).
3. **Auth, Resolver & Leafnode Correctness**: Fixes wildcard permission enforcement so `>` is no longer permitted by a `*` token, rejects invalid sentinel JWTs before auth callout, enables multi-operator shared system accounts (`#8989`), fixes account resolver gateway sync and timestamp-rollback rejection (`#8866`, `#9016`), and batches leafnode interest updates during gateway churn (`#8988`).
4. **January 15, 2027 N-Only Patch Policy**: Announced the same day (December 15, 2026), public NATS Server patches shift on **January 15, 2027** from maintaining both `N` and `N-1` (`2.15` + `2.14`) to patching **only the current minor line (`N`)**, with a **30-day transition window** after each new minor release (e.g., `2.15.x` receives public patches for 30 days after `2.16.0`). Extended `N-1` patching moves to Synadia Enterprise for NATS.

---

## Architecture & Technical Deep Dive

### 1. Post-Quantum Identity Migration (`#9004` — ML-DSA-44 & X-Wing)

- **Threat Model & Motivation (Synadia Dec 4, 2026)**: NATS decentralized auth (operator mode, JWTs, `.creds`) and centralized NKey auth rely on **Ed25519**. While Synadia noted that concrete proof of Ed25519 compromise was not confirmed at publication, it moved proactively to ship a drop-in, backwards-compatible NIST FIPS 204 migration path before any break could invalidate chain-of-trust transitions. (Note: centralized username/password and shared-secret token auth do not depend on Ed25519, though Synadia still recommends NKeys over static secrets.)
- **Cryptographic Stack (`jwt/v2 v2.9.1`, `nkeys v0.5.1`)**:
  - **Signatures**: **ML-DSA-44** (FIPS 204 security level 2) is the new default signing algorithm for operator, account, and user JWTs as well as client and leafnode NKey handshakes.
  - **Auth Callout Encryption**: Supports **ML-DSA** signatures and **X-Wing** (hybrid ML-KEM-768 + X25519) encryption with dual-key support so auth-callout services can migrate incrementally without breaking legacy clients.
  - **Identity Continuity & Aliasing**: Operator and account identities are migrated first by cryptographically aliasing new post-quantum identities to existing Ed25519 identities _while Ed25519 is still trusted_. Accounts retain their identity without re-keying every subject export/import at once, and user/app credentials can be rotated on each team's own timeline.
  - **Policy & Telemetry**: Server configuration adds `allowed_algorithms` to enforce a phased cutover (accept Ed25519 + ML-DSA during rollout, then restrict to ML-DSA). `/varz` exposes `allowed_algorithms` and `key_algorithms`, and `/idz` exposes `alt_ids`.
- **Cross-Ecosystem Alignment**: Mirrors the exact late-2026 PQC posture shift in [Iroh 1.7.0 (`X25519MLKEM768`)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md) and Talos 1.15 (`P-384` / `ML-DSA`).

### 2. Core Server, Resolver & Leafnode Hardening

| Change                                         | PR / Reference            | Operational Impact                                                                                                                                                                                             |
| :--------------------------------------------- | :------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Live feature-flag reload**                   | `#8999`                   | Reloading config now applies feature flags (e.g., enabling `js_ack_fc_v2`) without server restarts.                                                                                                            |
| **Lock-free client connect/disconnect counts** | `#8905`                   | Removes an exclusive server lock during account connection-count updates, smoothing connection storms.                                                                                                         |
| **OCSP clock-skew tolerance & deadlock fix**   | `#9014`, `#9015`          | Adds `ocsp.allowed_clockskew` (default 30s) for local and route/gateway peer staples, logs server time on OCSP errors, and eliminates reload deadlocks on OCSP-enabled servers.                                |
| **Multi-operator & resolver convergence**      | `#8989`, `#8866`, `#9016` | Multi-operator clusters trust resolver updates/deletions from all configured operators and can share a system account; gateway resolver sync recovers missed/same-second JWTs and rejects older JWT rollbacks. |
| **Strict wildcard & auth-callout safety**      | `v2.15.4` / `v2.14.11`    | `>` is no longer permitted by a `*` token; invalid sentinel JWTs are rejected prior to auth callout; stream imports auto-restore after signing-key rotation (`#9013`).                                         |
| **Leafnode gateway interest batching**         | `#8988`                   | Batches interest updates during gateway traffic/close, preventing reconnect loops on hubs with dense leafnode topologies.                                                                                      |

### 3. JetStream Durability, Raft & Performance Fixes

- **Power-Loss Metadata Durability (`#8887`)**: `sync_always` now fsyncs newly created directories and message blocks so directory entries survive abrupt power outages; filestore metadata updates and encryption conversions recover cleanly after interrupted writes, and consumer recovery verifies metadata checksums.
- **Preventing Raft Quorum Loss & API Exhaustion (`#8972`, `#8939`)**: Remote account usage updates and consumer config updates no longer block route traffic on the JetStream lock (`#8972`), and consumer info lookups no longer wait on stream storage I/O (`#8939`).
- **Batch, Tombstone & Redelivery Correctness (`#8907`, `#8922`, `#8659`, `#8942`)**:
  - R1 atomic batches and counter increments enforce account limits on full stored data without partial commits (`#8907`).
  - Filestore compaction/truncation/recovery preserves deletion tombstones around empty blocks so deleted messages cannot reappear (`#8922`).
  - Deleting pending messages no longer accidentally acknowledges lower unacknowledged messages under `AckAll` (`#8659`).
  - Consumer snapshots apply reliably across leadership transitions, and replicated consumers attempt a final snapshot before closing stores during shutdown (`#8963`, `#8942`).
  - With `js_api_reply_v2`, mirror/source API reply subjects use the requesting server's JetStream domain so replies match domain-scoped leafnode permissions (`#8973`).

---

## Upgrade Caveats, Failure Modes & Release Policy

1. **Rolling-Upgrade Resolver Log Noise (`#8866`)**: During a rolling upgrade to `2.15.4`, older peers may reject account deletion tombstones from upgraded peers and log `DirResolver - Merging resulted in error: key to merge is not a valid public account key`—this is expected until all nodes finish upgrading.
2. **PQC Requires `2.15.4+` + Matching Client Libraries**: `v2.14.11` does **not** include `#9004` (ML-DSA / X-Wing). Additionally, operator/account aliasing must be completed while Ed25519 keys remain trusted, and Rust clients (`async-nats` / `nkeys`, tracked in [`async-nats` 0.45–0.53 audit](./async-nats-045-to-053-orbit-rs-cargo-feature-unification-and-2027-nats-release-policy-for-fleet-and-super-2026.md)) must support ML-DSA NKeys before restricting `allowed_algorithms`.
3. **Expired Maintainer Signing Key Notice**: On GitHub Releases, the `v2.15.4` and `v2.14.11` tag commits show committer GPG key `8993BAD6C5E51CD8` as expired—CI/Nix verification pipelines should pin release tarball SHA-256 digests rather than failing on expired GPG metadata until rotated.
4. **January 15, 2027 N-Only Patch Window**: Teams still on `2.14.x` lose public patch coverage on **January 15, 2027**. Going forward, self-hosted `fleet` / `super` clusters must budget for minor upgrades within **30 days** of each `2.16.0+` release (or contract Synadia Enterprise for `N-1` backports).

---

## Concrete Relevance to `developing-today/code` (`fleet`, `super`, `id`)

- **`fleet` & `super` Control Plane**: Upgrade `nats-server` to `v2.15.4` before **January 15, 2027** to stay on the supported `N` line, gain `sync_always` directory durability (`#8887`) and the Raft quorum-stall fix (`#8972`), and avoid `2.14.x` EOL.
- **Phased PQC Rollout**: Alias operator and account identities to **ML-DSA-44** promptly while keeping `allowed_algorithms` permissive during client rollout; verify `async-nats` / Rust `nkeys` ML-DSA support before locking out Ed25519, and monitor `/varz` (`key_algorithms`) and `/idz` (`alt_ids`).
- **Homelab / Edge Leafnodes**: Use `#8988` (leafnode interest batching) and `js_api_reply_v2` (`#8973`) for hub-and-leaf topologies connecting homelab nodes to `fleet`/`super` hubs.
