# Research-Inventory Triage — Sync & Transport Part 3: Transport Adapters, Conformance, & Live Audio

- **Snapshot commit**: `9198bf5c85e48d85a3ad0d3a1af11a8d26623219`
- **Generated (UTC)**: `2026-12-09T21:04:43Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 11 un-issued `sync-and-transport` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0033`, `IDEA-0189`, `IDEA-0191`, `IDEA-0194`, `IDEA-0203`, `IDEA-0217`, `IDEA-0460`, `IDEA-0573`, `IDEA-0594`, `IDEA-0595`, `IDEA-0644`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21531`, `#21548`, `#21549`, `#5814`, `#6300`, `#13926`, `#13929`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (11 Entries)

| Entry ID    | Tier | Disposition                          | Target Packet / Existing Issue / Reason                                                                                                                                        |
| ----------- | ---- | ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `IDEA-0033` | 2    | **Clustered -> Packet Y3-A**         | Adapter certification fixture pack (`#5814` §7): pinned fixtures for frame schema, version negotiation, carrier framing, WSS/HTTPS, WebRTC/TCP-TLS/IPC, relay/auth.            |
| `IDEA-0189` | 3    | **Clustered -> Packet Y3-B**         | Evaluate alternative privacy/mesh transports beyond iroh (`nym`, `Veilid`, `Tor`, `Mycelium`, `Yggdrasil`, `tinc`, `headscale`/`tailscale`).                                   |
| `IDEA-0191` | 3    | **Flagged: open research direction** | BitTorrent-style chunk retrieval for large graph objects — explicitly marked "not adopted and not shipped"; evaluate against `bao-tree` (`IDEA-0643`) before filing.           |
| `IDEA-0194` | 3    | **Clustered -> Packet Y3-D**         | Cells deterministic cellular simulation (B3/S23 blinker fixture reproducing identical generations after snapshot, ECS recreation, and stepping).                               |
| `IDEA-0203` | 3    | **Clustered -> Packet Y3-B**         | Live MCP client/server surface for agents (stdio/HTTP server endpoint, transport, 1-to-1 MCP/bridge/world session binding, `#6300`).                                           |
| `IDEA-0217` | 3    | **Clustered -> Packet Y3-A**         | Transport negotiation and fallback ordering with deadlines, budgets, and per-peer memory (`#5791`, zero probing theatre).                                                      |
| `IDEA-0460` | 3    | **Clustered -> Packet Y3-A**         | Implement `CarrierMode::HttpsLongPoll` (30s RFC 6202 timeout using existing unused keepalive frame).                                                                           |
| `IDEA-0573` | 2    | **Deduped -> open `#21531`**         | WGPS Confidential Sync (PIO + 3D-RBSR) and CapTP pipelining (`/id-captp/1`) over iroh 1.x is verbatim `#21531`.                                                                |
| `IDEA-0594` | 2    | **Deduped -> open `#21548`**         | Canonical wire-invariant envelope (`ID-ENV/1`) over `#5808` postcard schema with signed asymmetric `reply_route` is verbatim `#21548`.                                         |
| `IDEA-0595` | 2    | **Clustered -> Packet Y3-B**         | Long-tail transport adapter wave (live MQTT v5, MCP wire daemon, IRCv3, Tor v3, Noise/Veilid, SMTP/IMAP, ActivityPub/ATProto under `config/transport-adapters/registry.json`). |
| `IDEA-0644` | 3    | **Clustered -> Packet Y3-C**         | Low-latency live audio and voice transport over QUIC Opus / Media over QUIC (MoQ) with WebRTC bridge and explicit recording-consent disclosure.                                |

## 2. Issue-Ready Packets

### Packet Y3-A: Adapter certification fixture pack (`#5814` §7), per-peer transport negotiation (`#5791`), and `CarrierMode::HttpsLongPoll`

- **Proposed title**: `feat(id-sync): add #5814 §7 adapter certification fixtures, per-peer transport negotiation (#5791), and CarrierMode::HttpsLongPoll`
- **Covers**: `IDEA-0033`, `IDEA-0217`, `IDEA-0460`
- **Problem statement**: Transport adapters lack the pinned `#5814` §7 certification fixture pack (requiring two independent implementations per certified cell), per-peer transport negotiation memory (`#5791`) to avoid redundant probing theatre, and the declared `CarrierMode::HttpsLongPoll` (30s RFC 6202 timeout).
- **Dedupe evidence**: `#21548` defines `ID-ENV/1` and `#21549` adds `[platforms.transport]` suitability declarations; `#5814` §7 certification fixtures, `#5791` per-peer negotiation memory, and `HttpsLongPoll` remain un-issued.
- **Acceptance sketch**:
  1. Populate the `#5814` §7 fixture pack and implement per-peer transport fallback memory with deadline/budget caps.
  2. Implement `CarrierMode::HttpsLongPoll` with 30s timeout and keepalive-frame reuse tests.

### Packet Y3-B: Long-tail transport adapter wave (live MCP daemon, MQTT v5, SMTP/IMAP, IRCv3, privacy overlays)

- **Proposed title**: `feat(id-sync,id-caps): promote long-tail ID-ENV/1 transport adapters (live MCP daemon, MQTT v5, SMTP/IMAP, IRCv3, Tor/Veilid)`
- **Covers**: `IDEA-0595`, `IDEA-0203`, `IDEA-0189`
- **Problem statement**: `mcp_bridge.rs` has no live stdio/HTTP server or session lifecycle (`#6300`), `device_bridge.rs` is an in-memory MQTT stub, and `config/transport-adapters/registry.json` needs conformance-certified long-tail carriers (SMTP/IMAP, IRCv3, Tor v3/Noise/Veilid/mesh evaluation) carrying `ID-ENV/1` unchanged.
- **Dedupe evidence**: `#21533` covers the ActivityPub bridge and REST/WS DPoP gateway; the live MCP wire daemon (`#6300`), real MQTT v5 client, SMTP/IMAP, IRCv3, and privacy-overlay adapters are un-issued.
- **Acceptance sketch**:
  1. Ship the live MCP stdio/Streamable-HTTP daemon binding one MCP session to one bridge and world session.
  2. Replace in-memory `device_bridge.rs` with a real MQTT v5 client and add registry-certified SMTP/IMAP, IRCv3, and Tor v3/Veilid evaluation slices.

### Packet Y3-C: Low-latency live audio/voice transport over QUIC Opus / Media over QUIC (MoQ)

- **Proposed title**: `feat(id-sync): specify and prototype sub-150ms QUIC Opus / MoQ live audio transport with WebRTC bridge and recording consent`
- **Covers**: `IDEA-0644`
- **Problem statement**: Interactive voice and live audio need sub-150ms Opus 20ms framing over iroh QUIC datagrams / IETF MoQ (plus a WebRTC browser bridge), scaling from direct P2P mesh (`<=6` speakers) to encrypted member-SFU forwarding with explicit recording-consent disclosure.
- **Dedupe evidence**: Checked open transport/media issues; no open issue covers QUIC Opus / MoQ live voice transport.
- **Acceptance sketch**:
  1. Specify the MoQ/QUIC datagram Opus profile, encrypted member-SFU relay contract, and recording-consent signaling.
  2. Prototype loopback/P2P latency benchmark verifying sub-150ms glass-to-glass audio frames.

### Packet Y3-D: Deterministic `Cells` B3/S23 snapshot/ECS recreation conformance fixture

- **Proposed title**: `test(id-worlds): add deterministic Cells (B3/S23 blinker) snapshot, ECS recreation, and stepping fixture`
- **Covers**: `IDEA-0194`
- **Problem statement**: Cross-client determinism needs the canonical B3/S23 blinker fixture with dead exterior and synchronous updates reproducing identical generations across snapshot, ECS recreation, and stepping.
- **Dedupe evidence**: Checked open `id-worlds` issues (`#21542` covers two-plane ECS execution, not the Cells B3/S23 snapshot-recreation fixture).
- **Acceptance sketch**:
  1. Add the B3/S23 blinker integration test asserting bit-identical generations before and after snapshot + ECS recreation.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0033` | 2 | **Clustered -> Packet Y3-A** | Adapter certification fixture pack (`#5814` §7): pinned fixtures for frame schema, version negotiation, carrier framing, WSS/HTTPS, WebRTC/TCP-TLS/IPC, relay/auth. |
     | `IDEA-0189` | 3 | **Clustered -> Packet Y3-B** | Evaluate alternative privacy/mesh transports beyond iroh (`nym`, `Veilid`, `Tor`, `Mycelium`, `Yggdrasil`, `tinc`, `headscale`/`tailscale`). |
     | `IDEA-0191` | 3 | **Flagged: open research direction** | BitTorrent-style chunk retrieval for large graph objects — explicitly marked "not adopted and not shipped"; evaluate against `bao-tree` (`IDEA-0643`) before filing. |
     | `IDEA-0194` | 3 | **Clustered -> Packet Y3-D** | Cells deterministic cellular simulation (B3/S23 blinker fixture reproducing identical generations after snapshot, ECS recreation, and stepping). |
     | `IDEA-0203` | 3 | **Clustered -> Packet Y3-B** | Live MCP client/server surface for agents (stdio/HTTP server endpoint, transport, 1-to-1 MCP/bridge/world session binding, `#6300`). |
     | `IDEA-0217` | 3 | **Clustered -> Packet Y3-A** | Transport negotiation and fallback ordering with deadlines, budgets, and per-peer memory (`#5791`, zero probing theatre). |
     | `IDEA-0460` | 3 | **Clustered -> Packet Y3-A** | Implement `CarrierMode::HttpsLongPoll` (30s RFC 6202 timeout using existing unused keepalive frame). |
     | `IDEA-0573` | 2 | **Deduped -> open `#21531`** | WGPS Confidential Sync (PIO + 3D-RBSR) and CapTP pipelining (`/id-captp/1`) over iroh 1.x is verbatim `#21531`. |
     | `IDEA-0594` | 2 | **Deduped -> open `#21548`** | Canonical wire-invariant envelope (`ID-ENV/1`) over `#5808` postcard schema with signed asymmetric `reply_route` is verbatim `#21548`. |
     | `IDEA-0595` | 2 | **Clustered -> Packet Y3-B** | Long-tail transport adapter wave (live MQTT v5, MCP wire daemon, IRCv3, Tor v3, Noise/Veilid, SMTP/IMAP, ActivityPub/ATProto under `config/transport-adapters/registry.json`). |
     | `IDEA-0644` | 3 | **Clustered -> Packet Y3-C** | Low-latency live audio and voice transport over QUIC Opus / Media over QUIC (MoQ) with WebRTC bridge and explicit recording-consent disclosure. |
