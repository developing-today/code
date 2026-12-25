# OpenMLS Async Storage Cancel-Safety & RFC 9420 Subgroup Branching for id (Starter Draft)

- **Slug**: `openmls-async-storage-and-subgroup-branching-for-id-starter`
- **Category**: Group Encryption & Async Runtime Safety
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [OpenMLS 0.9.0 & Main-Branch Async Storage, RFC 9420 Branching/ReInit & Provisional PQ Caveats (Late 2026 Refresh)](./openmls-09-async-storage-subgroup-branching-reinit-and-pq-caveats-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Design safe `OpenMLS` integration guardrails for `id`:

1. **Non-Cancellable Actor Wrapper**: Isolate `OpenMLS` `async` storage calls (`#1923`) inside a dedicated non-cancellable worker task so `tokio::select!` timeouts never corrupt group state.
2. **ReInit & Deterministic Time**: Exercise `RFC 9420 §11.2` `ReInitGroupBuilder` for future IANA PQ suite migration and `LeafNodeLifetimePolicy::VerifyAt` for deterministic offline tests.
