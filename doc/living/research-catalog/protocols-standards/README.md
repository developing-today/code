---
created: 2026-12-20
last-modified: 2026-12-23
revision: 3
---

# Protocols & Standards

| Entry                                                                  | Status            | Summary                                                                     | Tracking                     |
| ---------------------------------------------------------------------- | ----------------- | --------------------------------------------------------------------------- | ---------------------------- |
| [`id-graph-v1.md`](id-graph-v1.md)                                     | `Active Baseline` | Content-addressed object graph, triple index, and namespace leases          | `#27667`, `#27690`, `#28444` |
| [`id-run-v1.md`](id-run-v1.md)                                         | `Active Baseline` | Deterministic game/app run log, seed, and replay envelope                   | `#27664`, `#28438`           |
| [`id-leaderboard-v1.md`](id-leaderboard-v1.md)                         | `Active Baseline` | Trust-provenance standings schema with shard-merge and exclusions           | `#27664`, `#27700`           |
| [`id-wants-protocol.md`](id-wants-protocol.md)                         | `Active Baseline` | Capability declaration and host-enforced permission protocol                | `#27664`, `#28215`           |
| [`drive-patch-exchange-v2.md`](drive-patch-exchange-v2.md)             | `Active Baseline` | Immutable flat-folder mbox patch-series transport over Google Drive         | `#20785`, `#27621`, `#28658` |
| [`prosemirror-collab-steps.md`](prosemirror-collab-steps.md)           | `Active Baseline` | Authoritative step-rebased collaborative document sync contract             | `#28275`, `#28290`           |
| [`webtransport-webrtc.md`](webtransport-webrtc.md)                     | `Starter Draft`   | Browser HTTP/3 datagrams vs P2P SCTP/ICE data channels for real-time worlds | `#28664`, `#28659`, `#27692` |
| [`wasi-preview2-component-model.md`](wasi-preview2-component-model.md) | `Starter Draft`   | WIT-typed capability-isolated Wasm components for pure validators           | `#28665`, `#28659`, `#28438` |
| [`hrana-sqlite-wal.md`](hrana-sqlite-wal.md)                           | `Starter Draft`   | Pipelined remote SQLite & WAL frame replication semantics                   | `#28666`, `#28659`, `#27686` |
| [`bbs-doorsys-fossil.md`](bbs-doorsys-fossil.md)                       | `Starter Draft`   | Classic 52-line BBS dropfiles & serial session contracts for door games     | `#28667`, `#28659`, `#28318` |
| [`gopher-gemini-spartan.md`](gopher-gemini-spartan.md)                 | `Starter Draft`   | Minimal line-oriented hypertext protocols for constrained/text clients      | `#29321`, `#28659`, `#28318` |
| [`quic-masque-relays.md`](quic-masque-relays.md)                       | `Starter Draft`   | HTTP/3 CONNECT-UDP / CONNECT-IP proxying and NAT-traversal relays           | `#29321`, `#28659`, `#13926` |

## Change log

- r1 (2026-12-20): Initial category index with 6 protocol entries.
- r2 (2026-12-20): Added 4 Wave 5 Pass 1 starter drafts (`webtransport-webrtc`, `wasi-preview2-component-model`, `hrana-sqlite-wal`, `bbs-doorsys-fossil`).
- r3 (2026-12-23): Added 2 Pass 3 starter drafts (`gopher-gemini-spartan`, `quic-masque-relays`) under `#29321`.
