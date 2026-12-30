# Radicle Heartwood 1.2–1.10.3 (2025–2026): Sovereign Rust P2P Git Forge, Collaborative Objects, IANA Port & Radicle Garden

- **Slug**: `radicle-heartwood-12-to-110-2025-2026-sovereign-p2p-git-cobs-iana-port-and-garden-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related Catalog Items**:
  - [Radicle 1.10 COBs & Seed Nodes vs Drive Patch-Series for `developing-today/code` (Starter)](./radicle-110-cobs-and-seed-nodes-vs-drive-patch-series-for-code-starter.md)
  - [Syncthing v2.0+ SQLite Backend & 3-Connection BEP](./syncthing-v2-2025-2026-sqlite-backend-3-connection-bep-and-rolling-hash-removal-2026.md)
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)

## 1. Architecture & 2025–2026 Release Trajectory (`1.2` -> `1.10.3`)

**Radicle** (`radicle.dev`, Heartwood protocol, written in Rust) is a sovereign, local-first peer-to-peer code forge built natively on top of **Git** with no central server. Repositories, issues, patches, and code reviews are stored as cryptographically signed **Collaborative Objects (COBs)** inside Git DAGs tied to Ed25519 peer identities (with hardware-key support such as Nitrokey) and replicated across peers via gossip and always-on seed nodes ([radicle.dev Official Updates](https://bsky.app/profile/radicle.dev)).

- **Rapid 2025–2026 Release Cadence**: Following `1.0` in 2024, Radicle shipped `1.2.0` (Jun 2025), `1.3.0` (Aug 2025), `1.4.0 Lily` (Sep 2025), `1.5.0 Hibiscus` (Sep 2025), `1.6` (Jan 2026), **`1.7.0 Daffodil`** (Mar 18, 2026 — 226 commits plus an urgent security fix), **`1.8.0 Drosera`** (Mar 30, 2026 — security fix plus downgrade protections), `1.9.1` (May 22, 2026), and **`1.10.3`** (Sep 8, 2026) ([radicle.dev Official Updates](https://bsky.app/profile/radicle.dev), [OpenNet Git Releases](https://www.opennet.ru/keywords/git.html), [Evolu Comparison Docs](https://www.evolu.dev/docs/comparison)).
- **Protocol Standardization & Hosted Seeds**:
  - **IANA Registration (Aug 2025)**: IANA accepted Radicle into the official Service Name and Transport Protocol Port Number Registry ([radicle.dev Official Updates](https://bsky.app/profile/radicle.dev)).
  - **Radicle Garden (Jun 2, 2026)**: Launched managed, always-on hosted Radicle seed nodes to lower the availability barrier for solo developers and distributed teams who do not want to self-host 24/7 seeds.
  - **Radicle Desktop, Radicle CI & Independent Zig Port**: Ecosystem expanded with **Radicle Desktop** for local-first GUI collaboration, Lars Wirzenius's **Radicle CI** protocol integration (Dec 2025), and an independent Zig client/node implementation (`quint/radish`, 2026) validating protocol cleanliness outside Rust ([radicle.dev Official Updates](https://bsky.app/profile/radicle.dev), [Quint Daenen — radish](https://0x51.dev/)).

## 2. Design Trade-offs & Operational Failure Modes

- **Forward-Compatibility Edges in COBs**: In July 2025 (`1.2.1`), Radicle noted that changes to patch reviews were backwards-compatible but **not forwards-compatible**, causing older nodes to hide newer patches until upgraded ([radicle.dev Official Updates](https://bsky.app/profile/radicle.dev)).
- **Security & Downgrade Upgrades**: Both `1.7.0` and `1.8.0` (Mar 2026) carried urgent security and downgrade-protection patches requiring prompt seed-node upgrades—demonstrating that even decentralized P2P forges require disciplined fleet patch management.
- **Availability & Moderation**: Pure P2P laptops go offline, so production teams still rely on always-on homelab seeds or Radicle Garden; moderation is delegate-scoped rather than global, which prevents platform lock-in but requires explicit delegate-trust policies.

## 3. Cross-Platform, Wasm & Android Implications

- **Desktop / Homelab / NixOS**: Native Rust CLI (`rad`) and `radicle-node` daemon run cleanly on Linux/macOS/NixOS; an independent Zig implementation (`radish`) shows small-footprint systems viability.
- **Wasm & Android**: Because Heartwood relies on full Git object storage, persistent TCP/gossip sockets, and local filesystem repos, it is not a browser-Wasm runtime; web/mobile access typically goes through HTTP seed gateways or local-first desktop sync.

## 4. Concrete Relevance to Our Projects (`developing-today/code`, `id`, Homelab)

- **Decentralized Patch-Series Alternative**: Our current multi-agent `user:gdrive-patch-series` workflow stages `git format-patch` bundles in Google Drive when GitHub write access is unavailable. A homelab **Radicle `1.10+` seed node** (paired with Radicle CI) could serve as a native Git-DAG P2P patch/issue exchange layer with cryptographic Ed25519 provenance and zero cloud-drive MIME/quota friction.
- **`id` Collaborative Object Pattern**: Radicle's Git-backed COB CRDT model (signed per-peer refs + delegate quorum) offers a battle-tested reference for how `id` can structure verifiable, offline-first issue/review/metadata graphs.

## 5. Primary Citations & Links

1. [radicle.dev Official Release & Ecosystem Updates (`1.2`–`1.9.1`, IANA, Garden, CI)](https://bsky.app/profile/radicle.dev)
2. [Evolu Comparison Docs (`Radicle 1.10.3`, Sep 2026)](https://www.evolu.dev/docs/comparison)
3. [OpenNet Git Ecosystem Log (`Radicle 1.6`, Jan 2026)](https://www.opennet.ru/keywords/git.html)
4. [Quint Daenen — `quint/radish` Zig Radicle Client & Node (2026)](https://0x51.dev/)
