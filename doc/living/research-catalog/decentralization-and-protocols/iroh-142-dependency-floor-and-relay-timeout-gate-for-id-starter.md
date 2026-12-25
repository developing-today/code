# `iroh` 1.4.2 Minimum Dependency Floor & Relay Timeout Gate for `id` (Starter Draft)

- **Slug**: `iroh-142-dependency-floor-and-relay-timeout-gate-for-id-starter`
- **Category**: P2P Supply-Chain Security & Relay Availability
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [`iroh` 1.4.2 Security Advisory (`GHSA-9cgq-f6jg-g7w6`)](./iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026.md)
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Enforcing `iroh >= 1.4.2` in workspace `Cargo.lock` / `cargo-deny` rules and adding an adversarial mock-relay close-timeout regression test eliminates `GHSA-9cgq-f6jg-g7w6` across `id`, `iroh-blobs`, and `p2panda-net` dependencies.

## Open Questions & Prototype Plan

1. Audit `Cargo.lock` in `developing-today/code` for any `iroh < 1.4.2` resolution.
2. Add a local integration test simulating a relay that drops WebSocket close frames while holding TCP open, verifying home-relay reachability stays healthy.
