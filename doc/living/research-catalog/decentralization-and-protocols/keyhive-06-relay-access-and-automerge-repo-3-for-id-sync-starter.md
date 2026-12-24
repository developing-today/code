# Keyhive 0.6 Relay Access & automerge-repo 3.0 for id Sync (Starter Draft)

- **Slug**: `keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter`
- **Category**: Local-First Sync & E2EE Authorization
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Ink & Switch Local-First 2026 Stack: Keyhive 0.6, automerge-repo 3.0-alpha & Livelymerge](./ink-and-switch-beekem-keyhive-and-livelymerge-local-first-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Evaluate adopting Keyhive `0.6` (`Keyline`, `BeeKEM`, Relay-only access) and `automerge-repo 3.0` (`Subduction`) patterns inside `id`:

1. **Relay-Only Cloud Sync**: Authorize edge relays to store/forward ciphertext (preventing unauthenticated scraping) without placing relays in the BeeKEM decryption tree.
2. **Audit Gate**: Track Keyhive's first external cryptographic audit before enabling it for sensitive user data; use `certflow` diagrams to document `id` delegation rules.
