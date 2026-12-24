# Starter Draft: `UCAN 1.0` Delegation vs. `Meadowcap` & `NATS JWT` for `id` and `Fleet`

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
  - [meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)
  - [nats-212-atomic-batch-and-per-message-ttl-for-fleet-and-super.md](./nats-212-atomic-batch-and-per-message-ttl-for-fleet-and-super.md)

## Goal

Define a unified capability-authorization boundary across `id` (offline P2P), `Fleet` / `Super` (control plane), and Cloudflare Workers (`d1-gateway` / Nix cache), deciding where **UCAN 1.0** (`ucan/dlg@1.0.0`, `ucan/inv@1.0.0`) outperforms or complements **Meadowcap** and **NATS NKeys/JWT**.

## Open Questions for `r2`

1. Which Rust crate (`rs-ucan` vs. `pq-ucan` vs. custom `serde_ipld_dagcbor` verifier) provides the cleanest `wasm32` + Cloudflare Workers support for UCAN 1.0?
2. Can short-lived UCAN 1.0 delegations (e.g. 15–60 min `exp`) eliminate central revocation lookups at the Cloudflare edge while keeping auditability?
3. How should `id` map `did:key` / Ed25519 node identities to both Iroh EndpointIds and UCAN 1.0 `iss`/`aud`/`sub` principals?
