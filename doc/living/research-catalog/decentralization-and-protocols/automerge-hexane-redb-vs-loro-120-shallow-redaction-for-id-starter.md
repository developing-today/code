# Automerge Hexane/redb vs. Loro 1.20 Shallow Redaction for id (Starter Draft)

- **Slug**: `automerge-hexane-redb-vs-loro-120-shallow-redaction-for-id-starter`
- **Category**: Local-First CRDT Selection & Privacy Hygiene
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Automerge Mid-2026 (Hexane v1, redb, Iroh v1.0 Subduction & BeeKEM) vs. Loro 1.20 (Shallow Redaction & Wasm Hygiene)](./automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Evaluate Automerge's July 2026 stack against Loro `1.20.0` for `id`:

1. **Sync Storage & E2EE**: Track Automerge's `redb` sync server, `iroh v1.0` Subduction (desktop/mobile), and Keyhive/BeeKEM for E2EE group sync.
2. **Loro `1.20` Web Hygiene**: Document `ensureMergeable*` undo rules, peer-coordinated `shallow-snapshot` redaction, and build-time stripping of `loro_wasm_bg.wasm`'s external `sourceMappingURL`.
