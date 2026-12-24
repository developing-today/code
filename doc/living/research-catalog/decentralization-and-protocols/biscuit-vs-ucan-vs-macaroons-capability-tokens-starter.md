# Biscuit vs. UCAN 1.0 vs. Macaroons: Offline-Attenuatable Capability Tokens for `id` and `Fleet`

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Eclipse Biscuit (`biscuit-auth 6.0.0`): Ed25519 Datalog Capabilities](./biscuit-auth-datalog-offline-capabilities-rust-wasm-2026.md)
  - [UCAN 1.0 Delegation & Invocation](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)

## Scope & Research Questions

1. Compare **Eclipse Biscuit (`6.0.0`, Spec `v3.3`)**, **UCAN 1.0 (`ucan/dlg@1.0.0`)**, and **Macaroons** across cryptographic model (Ed25519 vs. `Varsig`/`ML-DSA` vs. HMAC), policy expressiveness (Datalog vs. `pol` matchers vs. caveats), wire size, and revocation strategies.
2. Benchmark Rust `wasm32` bundle size and verification latency in Cloudflare Workers for 1-hop, 3-hop, and 5-hop delegation chains.
3. Recommend a single capability token standard for `id` + `Fleet` + MCP/agentic tool delegation.

## Initial Takeaways & Gaps

- **Takeaway**: Biscuit wins on relational Datalog expressiveness and mature Rust/Wasm ergonomics; UCAN 1.0 wins on IPLD/DAG-CBOR native interop and post-quantum `Varsig` agility; Macaroons fit single-trust-domain symmetric HMAC services only.
- **Gap**: Needs `r2` Cloudflare Workers Wasm benchmark and revocation-list design.
