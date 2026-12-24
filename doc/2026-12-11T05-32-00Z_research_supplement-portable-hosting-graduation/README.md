# Research Supplement: Portable Hosting Shapes & Graduation/Evacuation (Track H §2)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md` (§2 _Four Portable Hosting Shapes (`IDEA-0455` + `IDEA-0021`)_ & §2.4 _Graduation and Evacuation Protocol_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `H7` (Container & runtime portability — OCI Standards), `H8` (Continuous SQLite WAL replication for single-node-to-hub graduation — Litestream), `H9` (Peer-to-hub & hub-to-peer evacuation over QUIC tickets — Iroh)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track H §2 defined the **Portability Invariant** ("same world, zero app rewrites" across Shape 1 Local P2P, Shape 2 Friend-Hosted Node, Shape 3 Community Hub, and Shape 4 Managed Multi-Region Hub) plus the bidirectional Graduation (`1 → 2 → 3 → 4`) and Evacuation (`4 → 3 → 1`) protocol. This supplement anchors those transitions in primary infrastructure standards: [Open Container Initiative (OCI)](https://opencontainers.org/), [Litestream](https://litestream.io/), and [Iroh](https://www.iroh.computer/).

## 2. Runtime Packaging & Zero-Vendor-Lock-In Hosting (`H7`)

The [Open Container Initiative (OCI)](https://opencontainers.org/) defines open specifications for image manifests, distribution registries, and container runtimes:

- **Separating Host Infrastructure from World Artifacts**: While `id` worlds themselves are portable content-addressed Wasm/Roc bundles (requiring zero containers), Shapes 2–4 host daemons (`id-hub`, search indexers, media relays) benefit from reproducible OCI images plus an explicit volume/state contract (`IDBUNDLE/2` + Track B store directory) so communities can migrate between any VPS, homelab, or cloud host without vendor-specific control planes.

## 3. Continuous State Graduation with SQLite WAL Replication (`H8`)

[Litestream](https://litestream.io/) demonstrates streaming SQLite Write-Ahead Log (WAL) frames continuously to S3-compatible object storage with point-in-time recovery and sub-second RPO:

- **Application to Shape 1 → Shape 2/3 Graduation**: A friend-hosted `id` node running embedded SQLite/Track B storage can stream WAL snapshots + content-addressed Track B blobs to an object bucket without downtime. When a world outgrows a laptop or home server, the target community hub restores directly from the latest WAL + blob checkpoint and assumes the active chain tip.

## 4. Bidirectional Evacuation Over Iroh Tickets (`H9`)

[Iroh](https://www.iroh.computer/) provides peer-to-peer QUIC networking with NAT hole-punching, relay fallback, and content-addressed BLAKE3 blob sync (`iroh-blobs`) addressed by cryptographic `NodeId` rather than DNS/IP:

| Transition               | Direction                     | Mechanical Guarantee                                                                                                                                                                                                                        |
| ------------------------ | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Graduation (`1 → 2 → 3`) | Local P2P → Friend Node / Hub | World peers grant a replication/hosting capability to the hub's `NodeId`; hub syncs Track B journal + blobs over Iroh and publishes an updated availability ticket                                                                          |
| Evacuation (`4 → 3 → 1`) | Managed Hub → Local P2P       | Because every peer can pull a complete signed `IDBUNDLE/2` + Track B journal tail via Iroh at any time, a hub shutdown or policy disagreement never strands the world; peers cut a new Iroh ticket and resume locally with zero app changes |

## 5. Primary Sources (Verified Live 2026-12-11)

- [Open Container Initiative (OCI) Specifications](https://opencontainers.org/)
- [Litestream — Streaming Replication for SQLite](https://litestream.io/)
- [Iroh — Peer-to-Peer QUIC Networking & Content-Addressed Sync](https://www.iroh.computer/)
