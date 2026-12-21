# Research Library Synchronized Status Tracker — Lane 2 Batch 004 (`decentralization-protocols`)

- **Lane:** `lane-2` (`decentralization-protocols`)
- **Batch ID:** `research-library-lane2-b004`
- **Series ID:** `research-library-lane2-b004-v1`
- **Base SHA:** `2b51edd38c6ec5667681758b81cdf2ff512db5d9`
- **Last Synchronized:** `2026-12-20T21:43:00-06:00`
- **Tracking Epics:** `#20785` (Research Library), `#13926` (Multi-Transport Reach), `#28444` (ROC Arcade Spec 3/3)
- **Disjointness Note:** 100% file-disjoint from Lane 2 Batches 001–003 (`STATUS-lane2.md`, `STATUS-lane2-b002.md`, `STATUS-lane2-b003.md`) and all Lane 1, Lane 3, and Lane 4 batches.

## Completed & Refreshed Items (Batch 004)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `ietf-moq-media-over-quic` | `protocol-standard` | `lane-2` | `Deep Research Complete` | `2026-12-20` | `2027-03-20` | `webtransport-webrtc`, `multi-transport-carriers`, `cloudflare-workerd`, `iroh`, `dtn-bundle-protocol-rfc9171-sneakernet` | `#20785`, `#28664`, `#28659`, `#13926`, `#28444` | `draft-ietf-moq-transport-23` (Nov 2026; RFC realistic in 2027) models Tracks -> Groups (join points) -> Subgroups -> immutable Objects; Cloudflare operates a 330+ city MoQ relay beta (recommends `draft-18`), Meta uses MoQ for Instagram Live ingest (Oct 2026); beware `moq-lite` vs. IETF draft interop split. | End-to-end interop test between Rust `moq-rs` publisher and Cloudflare `draft-18` relay for 50+ spectator fan-out; track `draft-ietf-moq-secure-objects`. |
| `p2panda-local-first-sync-stack` | `protocol-standard` | `lane-2` | `Deep Research Complete` | `2026-12-20` | `2027-03-20` | `iroh`, `multi-transport-carriers`, `offline-sync-revalidation`, `keyhive-subduction-local-first-e2ee`, `dtn-bundle-protocol-rfc9171-sneakernet` | `#20785`, `#13926`, `#27665`, `#27943`, `#28444` | `p2panda 0.7.1` (MIT/Apache-2.0, MSRV 1.96) runs `p2panda-net` on **Iroh 1.0**, stabilized its operation header (strict canonical CBOR headers + framed **Postcard** wire codec), added SQLite `CursorStore` crash recovery, and ships `p2panda-auth` (offline Access Control CRDT) + `p2panda-spaces` ahead of v1.0. | Evaluate `p2panda-auth` vs. Keyhive/Cedar for offline permission convergence; prototype WebTransport-to-Iroh bridge for browser peers. |
| `multi-transport-carriers` | `topic-concept` | `lane-2` | `Deep Research Complete` *(refreshed from Active Baseline)* | `2026-12-20` | `2027-03-20` | `iroh`, `offline-sync-revalidation`, `webtransport-webrtc`, `ietf-moq-media-over-quic`, `p2panda-local-first-sync-stack`, `dtn-bundle-protocol-rfc9171-sneakernet` | `#20785`, `#13926`, `#13929`, `#28444`, `#28664` | Grounds `#13929` `Carrier` contracts in Happy Eyeballs v3 (`draft-ietf-happy-happyeyeballs-v3`, Nov 2026 SVCB/protocol-grouped racing), DTN BPv7/BPSec (`RFC 9171`/`9172`), `<= 1,150 B` datagram MTU bounds, and synthetic fault-injection testing (`tc netem`/UDP-443 drop). | Build automated UDP-443 blackhole + asymmetric-link fault-injection harness in CI for `#13929`. |

## Starter Drafts Added (Recursive Discovery, Batch 004)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `dtn-bundle-protocol-rfc9171-sneakernet` | `protocol-standard` | `lane-2` | `Starter Draft` | `2026-12-20` | `2027-03-20` | `multi-transport-carriers`, `offline-sync-revalidation`, `p2panda-local-first-sync-stack` | `#20785`, `#13926`, `#13929`, `#28444` | BPv7 (RFC 9171) + BPSec (RFC 9172) provide CBOR store-and-forward custody bundles over heterogeneous CLAs (LoRa, BLE, USB/QR sneakernet). | Evaluate `dtn7-rs` / `bp7` Rust crates and bundle fragmentation vs. Bao verified chunks. |
| `keyhive-subduction-local-first-e2ee` | `protocol-standard` | `lane-2` | `Starter Draft` | `2026-12-20` | `2027-03-20` | `p2panda-local-first-sync-stack`, `offline-sync-revalidation`, `iroh` | `#20785`, `#27943`, `#28444` | Ink & Switch's Keyhive (causal group encryption + capability delegation) and Subduction sync layer power `automerge-repo 3.0` alpha. | Compare concurrent offline revocation semantics vs. `p2panda-auth`/DCGKA and IETF MLS. |
| `nostr-atproto-activitypub-federation` | `protocol-standard` | `lane-2` | `Starter Draft` | `2026-12-20` | `2027-03-20` | `iroh`, `p2panda-local-first-sync-stack`, `id-graph-v1` | `#20785`, `#28444` | Contrasts ActivityPub (instance-bound actors), AT Protocol (portable DIDs, PDS, MST/CAR repos, Lexicons), and Nostr (keypair + dumb relays). | Evaluate MST/CAR repo sync vs. `id-graph-v1` and Iroh/Willow namespaces. |

## Newly Queued Items (Lane 2 Backlog)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `a2a-over-moqt-agent-transport` | `protocol-standard` | `lane-2` | `Queued` | `null` | `2026-12-20` | `ietf-moq-media-over-quic`, `webtransport-webrtc` | `#20785`, `#28664` | `draft-a2a-moqt-transport` explores running AI Agent-to-Agent pub/sub streams directly over Media over QUIC relays. | Compare latency and auth (`draft-ietf-moq-c4m` CAT) vs. MCP/HTTP-SSE and NATS JetStream. |
| `postcard-vs-canonical-cbor-wire-codecs` | `protocol-standard` | `lane-2` | `Queued` | `null` | `2026-12-20` | `p2panda-local-first-sync-stack`, `dtn-bundle-protocol-rfc9171-sneakernet` | `#20785`, `#13929`, `#28444` | Splitting deterministic canonical CBOR (RFC 8949) for signed/hashed headers from framed `postcard` for compact Rust/embedded wire streams. | Benchmark Wasm/JS interop cost of `postcard` vs. canonical CBOR / FlatBuffers. |
| `iroh-blobs-vs-ipfs-bitswap-car` | `protocol-standard` | `lane-2` | `Queued` | `null` | `2026-12-20` | `iroh`, `nostr-atproto-activitypub-federation` | `#20785`, `#28444` | BLAKE3/Bao verified streaming in `iroh-blobs` vs. IPFS Bitswap/GraphSync/CAR content-addressed transfer on mobile & edge networks. | Compare handshake RTT, partial range-proof overhead, and R2/CDN cacheability. |
| `mesh-lora-meshtastic-reticulum-carriers` | `protocol-standard` | `lane-2` | `Queued` | `null` | `2026-12-20` | `multi-transport-carriers`, `dtn-bundle-protocol-rfc9171-sneakernet` | `#20785`, `#13926`, `#13929` | Ultra-low-bandwidth (~200 B MTU) LoRa mesh stacks (Reticulum LXMF, Meshtastic) as asymmetric/offline `Carrier` adapters. | Cryptographic header overhead budget and gateway bridging to NATS/Iroh. |
