# Willow `willow_test_vectors` Conformance & `willow_rs` vs. `willow-go` for `id` (Starter Draft)

- **Slug**: `willow-test-vectors-conformance-and-rust-vs-go-for-id-starter`
- **Category**: Willow Wire Conformance & Mobile Packaging
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Willow Protocol Ecosystem (Late 2026 Refresh)](./willow-protocol-codeberg-migration-willow-go-gomobile-and-test-vectors-2026-refresh.md)
  - [Willow'25, Meadowcap & Drop Format for `id` Offline Sync](./willow25-meadowcap-and-drop-format-for-id-offline-sync.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Integrating the **3,592 official `willow_test_vectors`** from Codeberg into `id`'s Rust test suite—while pairing `willow_rs` directly with `iroh >= 1.4.2` instead of the stale `iroh-willow` crate—ensures wire-level safety against attacker-supplied decoder inputs.

## Open Questions & Prototype Plan

1. Pin the Codeberg `willow_test_vectors` revision in Nix and run negative decoder vectors against `id`'s Willow/Meadowcap parser.
2. Track `willow-go` Phase 2 Confidential Sync progress as an independent cross-implementation interop test peer.
