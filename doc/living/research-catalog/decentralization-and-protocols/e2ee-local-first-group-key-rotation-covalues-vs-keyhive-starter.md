# E2EE Local-First Group Key Rotation: Jazz CoValues vs. Keyhive / BeeKEM

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Jazz (`garden-co/jazz`): CoValues, `cojson` & E2EE Local-First CRDTs](./jazz-covalues-cojson-e2ee-local-first-crdt-2026.md)

## Scope & Research Questions

1. Compare Jazz's per-member sealed `readKey` rotation on `Group` CoValues against Keyhive / BeeKEM (MLS-inspired tree-based CGKA) for concurrent offline revocations, post-compromise security (PCS), and group scaling (`10` vs. `1,000` members).
2. Analyze how `id-hosted` client-encrypted blobs on Cloudflare can adopt zero-knowledge relay sync (`KnownStateMessage` / `NewContentMessage` or SedimenTree) without exposing plaintext metadata.
3. Evaluate bandwidth and CPU overhead of group-log replay verification on mobile/Wasm clients.

## Initial Takeaways & Gaps

- **Takeaway**: Per-member sealed `readKey` rotation is simple and pragmatic for small collaborative groups (<100 members), while BeeKEM/MLS tree-based key agreement scales logarithmically for large concurrent groups.
- **Gap**: Needs `r2` formal comparison of concurrent admin-revocation conflict resolution.
