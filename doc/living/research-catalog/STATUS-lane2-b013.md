# Research Library Status Tracker — Lane 2 (Decentralization & Protocols), Batch 013

- **Lane**: `lane-2` (`decentralization-and-protocols`)
- **Series ID**: `research-library-lane2-b013-v1`
- **Base Commit**: `382f3208ee90cc0456aa214ecfa88fe89ff8461b` (`origin/main`)
- **Updated At**: `2026-12-21T12:28:00Z`
- **Tracking Epic**: `#20785` (Research Library Programme)
- **Scope**: 100% file-disjoint from Lane 2 Batches 001–012 and Lanes 1, 3, 4.

## Completed & Starter-Draft Items (Batch 013)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
|---|---|---|---|---|---|---|---|---|---|
| `keyhive-subduction-local-first-causal-e2ee` | `protocols-standards` | `lane-2` | `deep-research-complete` | `2026-12-21` | `2027-03-21` | [beekem-causal-cgka-concurrent-revocation](./protocols-standards/beekem-causal-cgka-concurrent-revocation.md), [iroh](./software-tools/iroh.md), [offline-sync-revalidation](./crosscutting/offline-sync-revalidation.md) | `Refs #20785` | Keyhive (BeeKEM causal CGKA + Ed25519 capability DAGs) + Subduction (successor to Beelay) provide partition-tolerant local-first E2EE via 3-phase membership-first sync; pre-alpha and unaudited, so adopt the 3-phase boundary now and wait for audited 1.0 before shipping. | Needs formal audit tracking and Subduction wire-protocol spec once stabilized. |
| `rfc9297-rfc9298-http3-datagrams-masque-connect-udp` | `protocols-standards` | `lane-2` | `deep-research-complete` | `2026-12-21` | `2027-03-21` | [masque-connect-ip-rfc9484-mesh-tunneling](./protocols-standards/masque-connect-ip-rfc9484-mesh-tunneling.md), [webtransport-webrtc](./protocols-standards/webtransport-webrtc.md), [multi-transport-carriers](./topics-concepts/multi-transport-carriers.md) | `Refs #20785` | MASQUE (`RFC 9297` Datagrams/Capsules + `RFC 9298` `CONNECT-UDP`) proxies UDP over HTTP/3 port 443 (proven by iCloud Private Relay & Cloudflare WARP); never downgrade oversized datagrams to TCP capsules (RFC 9298 §6.1) and always gate self-hosted relays with auth + CIDR allowlists. | Need self-hosted Rust `quiche`/`h3` MASQUE relay benchmark vs. `iroh-relay`. |
| `peritext-rich-text-crdt-concurrent-formatting` | `topics-concepts` | `lane-2` | `deep-research-complete` | `2026-12-21` | `2027-03-21` | [automerge-prosemirror-rich-text-bridge](./software-tools/automerge-prosemirror-rich-text-bridge.md), [prosemirror](./software-tools/prosemirror.md), [crdts-vs-operational-transform](./topics-concepts/crdts-vs-operational-transform.md) | `Refs #20785` | Peritext decouples `addMark`/`removeMark` spans from character-ID text CRDTs with per-mark boundary expansion rules (bold expands after; links/comments do not), preventing overlapping-mark anomalies in Automerge/Loro rich text for `Super`. | Need benchmark of `@automerge/prosemirror` vs. `loro-prosemirror` on 50 KB+ docs. |
| `beekem-causal-cgka-concurrent-revocation` | `protocols-standards` | `lane-2` | `starter-draft` | `2026-12-21` | `2027-01-21` | [keyhive-subduction-local-first-causal-e2ee](./protocols-standards/keyhive-subduction-local-first-causal-e2ee.md) | `Refs #20785` | Causal CGKA provides FS/PCS without a central MLS Delivery Service. | Needs overhead comparison against Causal TreeKEM and DCGKA. |
| `masque-connect-ip-rfc9484-mesh-tunneling` | `protocols-standards` | `lane-2` | `starter-draft` | `2026-12-21` | `2027-01-21` | [rfc9297-rfc9298-http3-datagrams-masque-connect-udp](./protocols-standards/rfc9297-rfc9298-http3-datagrams-masque-connect-udp.md) | `Refs #20785` | RFC 9484 tunnels full L3 IP packets over HTTP/3 port 443 (used by Cloudflare WARP). | Needs CPU/throughput comparison vs. kernel WireGuard and open server survey. |
| `automerge-prosemirror-rich-text-bridge` | `software-tools` | `lane-2` | `starter-draft` | `2026-12-21` | `2027-01-21` | [peritext-rich-text-crdt-concurrent-formatting](./topics-concepts/peritext-rich-text-crdt-concurrent-formatting.md), [prosemirror](./software-tools/prosemirror.md) | `Refs #20785` | Beta official bridge mapping Automerge rich-text schema to ProseMirror via `init(handle, ["text"])`. | Needs latency benchmark and custom block-node mapping design for `Super`. |

## Recursively Queued Next Items (Lane 2 Backlog)

1. `beekem-causal-cgka-concurrent-revocation` — Promote starter draft to full deep research (BeeKEM vs. Causal TreeKEM vs. DCGKA).
2. `masque-connect-ip-rfc9484-mesh-tunneling` — Promote starter draft to full deep research (RFC 9484 L3 tunneling vs. WireGuard/Tailscale).
3. `automerge-prosemirror-rich-text-bridge` — Promote starter draft to full deep research (`@automerge/prosemirror` vs. `loro-prosemirror` vs. `y-prosemirror`).
4. `dtn-bundle-protocol-v7-rfc9171-offline-sneakernet` — Promote DTN Bundle Protocol v7 (RFC 9171) & BPSec (RFC 9172) for air-gapped/intermittent sync.
