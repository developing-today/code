# Willow Drop Format & Sneakerweb Offline-First Sync

- **Slug**: `willow-drop-format-sneakerweb-sync`
- **Category**: `protocols-standards`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [BLAKE3 Multi-Blob SIMD `hash_many` Optimization](../topics-concepts/blake3-simd-hash-many-small-blob-throughput.md)
  - [Multi-Transport Carriers](../topics-concepts/multi-transport-carriers.md)
  - [Drive Patch Exchange v2](./drive-patch-exchange-v2.md)

## Overview

**Willow's Drop Format** (`willowprotocol.org`, showcased at DWeb Camp 2026 as the foundation for _"sneakerweb"_ offline data exchange) specifies an immutable, self-verifying file/archive container for transporting Willow 3D namespace entries, payloads, and **Meadowcap** capability authorizations over non-interactive media (USB drives, QR/optical transfers, SD cards, or cloud-folder dropboxes).

## Open Questions for Deep Research (`r2`)

1. Specify the exact binary encoding, Meadowcap signature verification, and partial-import merge rules of Willow's Drop Format.
2. Compare Willow Drop Format against our `drive-patch-exchange-v2` / `r3` bundle contract for air-gapped or Google Drive-mediated asynchronous state sync.

## Primary Links

- [DWeb Camp 2026 Schedule — Sneakerweb, Willow, Meadowcap & Drop Format](https://talx.dod.ngo/dwebcamp-2026/schedule/)
- [Restoration Software ADR-1 — Willow, Iroh & P2P Protocol Evaluation](https://restoration.software/posts/adr-1/)
