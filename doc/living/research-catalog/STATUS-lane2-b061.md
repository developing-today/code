---
lane: "decentralization-and-protocols"
batch: "lane2-b061"
date: "2026-12-24"
base_commit: "9c8ede4b2b05260441d14d1301466485ddb39e72"
refs:
  - "#20785"
---

# Research Library Status — Lane 2 (`decentralization-and-protocols`), Batch `lane2-b061`

## Completed in `lane2-b061`

- **New `r2` Deep Articles (2)**:
  - [`bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md`](./decentralization-and-protocols/bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md) — Bab hash-function-agnostic verified streaming spec & `WILLIAM3` (no chunk indices, length-bound inner `t`, distinct IVs, $O(1)$ length proofs) vs. BLAKE3 / `bao-tree` and Willow Confidential Sync.
  - [`subduction-sedimentree-and-subduction-iroh-encrypted-p2p-crdt-sync-2026.md`](./decentralization-and-protocols/subduction-sedimentree-and-subduction-iroh-encrypted-p2p-crdt-sync-2026.md) — Ink & Switch Subduction (`v0.23.0` nightly, `subduction_core v0.20.0`, `subduction_iroh`, Sedimentree leading-zero-byte strata, NixOS flake, `automerge-repo 3.0 Alpha`) + `samod` sans-IO + Loro `1.20.0` DoS (`#1349`) & SSTable block-cache (`#1367`) hardening.
- **Refreshed `r2` Article (1)**:
  - [`nats-215-4-dec-2026-adr62-desired-state-adr63-backups-and-pq-xwing-refresh-2026.md`](./decentralization-and-protocols/nats-215-4-dec-2026-adr62-desired-state-adr63-backups-and-pq-xwing-refresh-2026.md) — NATS Server `2.15` (`v2.15.4`, Dec 15, 2026): ML-DSA JWTs/NKeys & X-Wing auth callouts (`#9004`), ADR-62 desired-state metalayer & node evacuation, ADR-63 Backup v2 (including memory streams), `default_max_consumers: 1000`, live `js_ack_fc_v2` reload (`#8999`), lock-free account connection counts (`#8905`), and `ocsp.allowed_clockskew` (`#9014`).
- **New `r1` Starter Drafts (3)**:
  - [`bab-william3-length-proofs-and-willow-confidential-sync-for-id-starter.md`](./decentralization-and-protocols/bab-william3-length-proofs-and-willow-confidential-sync-for-id-starter.md)
  - [`subduction-iroh-sedimentree-and-nixos-sync-node-for-id-and-fleet-starter.md`](./decentralization-and-protocols/subduction-iroh-sedimentree-and-nixos-sync-node-for-id-and-fleet-starter.md)
  - [`nats-215-4-adr62-evacuate-and-pq-xwing-auth-callout-for-fleet-starter.md`](./decentralization-and-protocols/nats-215-4-adr62-evacuate-and-pq-xwing-auth-callout-for-fleet-starter.md)

## Queued for Next Batches (`lane2-b062+`)

1. `reed-prefix-authentication-vs-bamboo-and-certificate-transparency-2026` — Aljoscha Meyer's Reed prefix-authentication scheme superseding Bamboo for append-only P2P logs.
2. `iroh-gossip-and-p2panda-net-supervisor-actor-fault-isolation-2026` — Epidemic broadcast trees in `iroh-gossip` vs. `p2panda-net` supervisor/actor isolation for mobile mesh clients.
3. `keyhive-06-keyline-causal-encryption-and-cgka-vs-mls-rfc9420-2026` — Keyhive `0.6` Keyline authority graph, causal encryption, and canonical codec vs. MLS (RFC 9420) for local-first groups.
4. `http3-masque-connect-udp-and-connect-ip-proxies-over-cloudflare-2026` — MASQUE (`RFC 9298` / `RFC 9484`) proxying for NAT-restricted Iroh/QUIC and homelab ingress.
