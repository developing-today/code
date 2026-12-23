# Research Library Status Tracker — Lane 2 (Decentralization & Protocols) — Batch 012

- **Batch ID:** `research-library-lane2-b012-v1`
- **Lane:** `lane-2 (decentralization-and-protocols)`
- **Base Commit:** `c9a3f8aa40ebdbd2c6070f43ca8b0ed8adaf3947` (`origin/main`)
- **Tracking Epic:** `Refs #20785`
- **Last Updated (UTC):** `2026-12-21T11:56:00Z`
- **Verification:** `compiled_by_producer: false` (`statically_audited_only` — docs-only batch; 0 broken relative links, clean `git diff --cached --check`, clean `git apply --check`)

## Completed & Added Items (Batch 012)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `p2p-nat-traversal-hole-punching-derp-iroh-relays` | `protocol-standard` | `lane-2` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`tailscale-derp-relay-protocol.md`](protocols-standards/tailscale-derp-relay-protocol.md), [`iroh.md`](software-tools/iroh.md), [`webtransport-webrtc.md`](protocols-standards/webtransport-webrtc.md) | `Refs #20785` | Relay-first (TCP 443 HTTPS→WS) + parallel UDP/QUIC hole punching gives zero-wait startup and seamless Wi-Fi/5G mobility; stateless relays never decrypt QUIC/TLS 1.3; browsers still need WebRTC for direct hole punching. | Benchmark self-hosted `iroh-relay` failover latency & cellular CGNAT direct-path hit rates on `Fleet`. |
| `nats-decentralized-jwt-nkeys-accounts-leaf-auth` | `protocol-standard` | `lane-2` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`nsc-nats-nkeys-jwt-tooling.md`](software-tools/nsc-nats-nkeys-jwt-tooling.md), [`security-fail-closed-jurisdictions.md`](crosscutting/security-fail-closed-jurisdictions.md) | `Refs #20785` | Operator→Account→User Ed25519 NKey trust chain eliminates server-side user DBs; scoped signing keys (ADR-14) bound leaked-key blast radius; live push revocation disconnects active sessions. | Design GitOps Account JWT push + `auth_callout` integration with SpiceDB/OIDC for `Super`. |
| `local-first-crdt-tombstone-compaction-schema-evolution` | `topic-concept` | `lane-2` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`cambria-lenses-local-first-schema-migration.md`](topics-concepts/cambria-lenses-local-first-schema-migration.md), [`crdts-vs-operational-transform.md`](topics-concepts/crdts-vs-operational-transform.md) | `Refs #20785`, `#28275` | Yjs `gc: true` + separate snapshot DB vs. Automerge/Loro full history + epoch cutovers; local-first schemas require additive-only fields, unknown-field preservation, and mixed-version sync CI tests. | Evaluate Automerge shallow snapshots & define document epoch cutover protocol for `id`/`Super`. |
| `tailscale-derp-relay-protocol` | `protocol-standard` | `lane-2` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`p2p-nat-traversal-hole-punching-derp-iroh-relays.md`](protocols-standards/p2p-nat-traversal-hole-punching-derp-iroh-relays.md) | `Refs #20785` | Key-addressed HTTPS/443 relay framing shared in lineage by Tailscale `derper` and `iroh-relay`. | Wire-framing comparison, WebSocket HoL blocking under packet loss & DoS rate limiting. |
| `nsc-nats-nkeys-jwt-tooling` | `software-tool` | `lane-2` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`nats-decentralized-jwt-nkeys-accounts-leaf-auth.md`](protocols-standards/nats-decentralized-jwt-nkeys-accounts-leaf-auth.md) | `Refs #20785` | Offline Ed25519 NKey/JWT lifecycle CLI (`nsc` / `nats auth`) with encrypted operator backups. | GitOps Account JWT automation & zero-downtime scoped signing key rotation. |
| `cambria-lenses-local-first-schema-migration` | `topic-concept` | `lane-2` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`local-first-crdt-tombstone-compaction-schema-evolution.md`](topics-concepts/local-first-crdt-tombstone-compaction-schema-evolution.md) | `Refs #20785` | Ink & Switch bidirectional YAML/JSON lenses translating documents, JSON Patches & schemas across versions. | Patch-atomization overhead vs. direct Rust/Wasm adapters & non-bijective edit handling. |

## Recursively Queued Next-Batch Candidates (Lane 2)

- `tailscale-derp-relay-protocol` (upgrade `r1` → `r2` with `derper` vs. `iroh-relay` framing & DoS protection)
- `nsc-nats-nkeys-jwt-tooling` (upgrade `r1` → `r2` with GitOps & `auth_callout` patterns)
- `cambria-lenses-local-first-schema-migration` (upgrade `r1` → `r2` with Automerge shallow snapshots & Rust adapters)
- `nats-auth-callout-external-oidc-spicedb` (new `r1`/`r2` — delegating NATS client auth to external OIDC/ReBAC services)
- `causal-stability-dotted-version-vectors-gc` (new `r1`/`r2` — formal causal stability barriers for safe decentralized CRDT GC)
