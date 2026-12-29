# Multipath QUIC (`RFC 10069` / `draft-ietf-quic-multipath-21`) & Rust QUIC Implementations (2026)

- **Slug**: `draft-ietf-quic-multipath-rfc-10069-and-rust-quic-implementations-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b060`
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Starter: RFC 10069 Multipath QUIC & `noq` Path Policy for `id` and `Fleet`](./quic-multipath-rfc-10069-and-noq-path-policy-for-id-and-fleet-starter.md)
  - [`noq` QUIC & `iroh-blobs` 1.0 Modular P2P Transport Refresh (2026)](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
  - [Starter: `noq` QUIC Multipath `qlog` Diagnostics for `id` and `Fleet`](./noq-quic-multipath-qlog-diagnostics-for-id-and-fleet-starter.md)

## Executive Summary

On **November 7, 2026**, the IETF published **`RFC 10069`: _Managing Multiple Paths for a QUIC Connection_** (finalizing `draft-ietf-quic-multipath-21`, March 17, 2026) as a Proposed Standard, followed on December 1, 2026 by `draft-huitema-quic-qlog-multipath` for structured multipath diagnostics ([RFC 10069](https://www.rfc-editor.org/info/rfc10069/), [RFC 10069 History](https://datatracker.ietf.org/doc/rfc10069/history/), [qlog Multipath Draft](https://datatracker.ietf.org/doc/draft-huitema-quic-qlog-multipath/)). Unlike RFC 9000 connection migration—which switches a single active path—RFC 10069 enables **simultaneous multi-path usage** over one QUIC connection via explicit monotonic path IDs and per-path packet number spaces.

In the Rust ecosystem, multipath support diverged cleanly across three stacks in 2026:

1. **`noq` (n0's fork of `quinn`, powering `iroh >= 0.96`)**: Implements QUIC Multipath, QUIC Address Discovery (QAD), and QUIC NAT Traversal (QNT) on top of `noq-proto` (sans-IO), interoperability-tested against `picoquic` ([noq Announcement](https://www.iroh.computer/blog/noq-announcement), [noq Repository](https://github.com/zakura-core/iroh-quinn)).
2. **`quinn` (`0.11` / `quinn-udp 0.6.3`)**: Remains the battle-tested single-path Rust QUIC baseline (used by `h3` and Hickory DNS) without merging full multipath into mainline `0.11` ([Quinn vs TQUIC](https://faun.dev/toolbox/quinn-vs-tquic/)).
3. **`TQUIC` (Tencent)**: Ships integrated IETF QUIC v1 + HTTP/3 + Multipath QUIC with pluggable CUBIC/BBR/BBRv3/COPA congestion controllers and formal Ivy conformance checking ([Quinn vs TQUIC](https://faun.dev/toolbox/quinn-vs-tquic/)).

## Architecture & Wire Mechanics (`RFC 10069`)

- **Negotiation (`initial_max_path_id`, parameter `0x3e`)**: Variable-length integer capped at `$2^{32} - 1$` due to AEAD nonce construction. Must **not** be remembered across 0-RTT/subsequent connections. Requires an AEAD with a nonce length of at least 12 bytes (96-bit `Path-And-Packet-Number` XORed with IV); otherwise endpoints MUST abort with `TRANSPORT_PARAMETER_ERROR` ([draft-ietf-quic-multipath-21](https://datatracker.ietf.org/doc/html/draft-ietf-quic-multipath-21)).
- **Per-Path Packet Number Spaces**: Each path ID (`0` for the initial path, monotonically increasing, never reused) gets its own packet number space starting at `0`. This lets congestion control and loss recovery run independently per path (e.g., Wi-Fi vs. cellular or direct UDP vs. Iroh relay) without cross-path reordering triggering spurious loss recovery ([RFC 10069](https://www.rfc-editor.org/info/rfc10069/)).
- **1-RTT-Only Path-Control Frames**: Receiving any multipath frame outside 1-RTT packets MUST trigger `PROTOCOL_VIOLATION`. Core frames:
  - `PATH_ABANDON` (`0x3e75`): Signals permanent closure of a path ID (carries Path ID + Error Code; abandoned path IDs can never be reused).
  - `PATH_STATUS_AVAILABLE` / `PATH_STATUS_BACKUP`: Per-path preference signaling with a monotonic Path Status Sequence Number; can be bundled with `PATH_NEW_CONNECTION_ID` or `PATH_RESPONSE` before/during path initiation.
  - `MAX_PATH_ID`, `PATHS_BLOCKED`, and `PATH_CIDS_BLOCKED`: Flow-control limits on concurrent path IDs and per-path Connection IDs.
- **Explicitly Out of Scope**: RFC 10069 deliberately does **not** specify address discovery (delegated to QAD/ICE/out-of-band) or packet scheduling policy across open paths.

## Design Trade-Offs Across Rust QUIC Stacks

| Stack                   | Multipath (`RFC 10069`)             | NAT / P2P Extensions           | HTTP/3 & Ecosystem                      | Best Fit                                                 |
| ----------------------- | ----------------------------------- | ------------------------------ | --------------------------------------- | -------------------------------------------------------- |
| **`noq` (`noq-proto`)** | Yes (interop-tested vs. `picoquic`) | QAD + QNT + Iroh relay-as-path | Powers `iroh 1.x`                       | P2P direct + relay simultaneous paths (`id`, `Fleet`)    |
| **`quinn` (`0.11`)**    | No (single-path migration only)     | Standard RFC 9000/9221         | Broadest Rust ecosystem (`h3`, Hickory) | Standard client/server HTTP/3 & DNS-over-QUIC            |
| **`TQUIC`**             | Yes                                 | No QAD/QNT                     | Built-in HTTP/3 + BBRv3/COPA            | High-throughput edge/CDN HTTP/3 & mobile WAN aggregation |

## Failure Modes & Mitigations

1. **Path ID Exhaustion & Unclosed Failed Probes**: Because path IDs are monotonic and never reused, if a client initiates a path whose validation fails, it MUST explicitly abandon the path via `PATH_ABANDON` so the peer can raise `MAX_PATH_ID`; otherwise mobile networks with frequent IP churn hit `PATHS_BLOCKED` ([draft-ietf-quic-multipath-21](https://datatracker.ietf.org/doc/html/draft-ietf-quic-multipath-21)).
2. **Packet Reordering & Head-of-Line Buffer Bloat**: Even though each path has its own packet number space, splitting one QUIC stream across high-RTT (relay/cellular) and low-RTT (direct/Wi-Fi) paths causes receiver-side stream reassembly stalls. Mark relay/cellular paths `PATH_STATUS_BACKUP` unless direct paths degrade ([RFC 10069](https://www.rfc-editor.org/info/rfc10069/)).
3. **Middlebox & Enterprise Firewall Ossification**: RFC 10069 is a negotiated extension with no assumed browser, firewall, or load-balancer awareness ([QUIC Connection Migration Analysis](https://aaronstovall.com/blog/quic-connection-migration-challenges-traditional-flow-troubleshooting-assumptions/)). Always support graceful fallback to single-path QUIC when `initial_max_path_id` is absent.
4. **Telemetry Blind Spots**: Standard single-path `qlog` misses per-path abandonment and status transitions; adopt `draft-huitema-quic-qlog-multipath` events when debugging mobile Wi-Fi ↔ cellular handoffs.

## Relevance to `developing-today/code` (`id`, `Fleet`, `Super`, Cloudflare)

- **`id` & `Fleet` Mobile/LAN Handoffs**: Since `iroh 1.x` already runs on `noq`, treating the Iroh relay as a `PATH_STATUS_BACKUP` path alongside a direct Wi-Fi/Tailscale/LAN `PATH_STATUS_AVAILABLE` path eliminates the old "fake NAT around Quinn" hacks that confused congestion control ([noq Announcement](https://www.iroh.computer/blog/noq-announcement)).
- **Browser / Wasm Caveat**: Browsers and Cloudflare Workers WebTransport do not yet expose RFC 10069 multipath controls; multipath applies strictly to native Rust/Android/iOS/desktop `noq`/`iroh` endpoints.

## Epistemic Classification

- **Verified Facts**: RFC 10069 publication on Nov 7, 2026 (`doi:10.17487/RFC10069`), `initial_max_path_id` (`0x3e`), `PATH_ABANDON` (`0x3e75`), `PATH_STATUS_AVAILABLE`/`BACKUP`, 12-byte AEAD nonce floor, per-path packet number spaces, `draft-huitema-quic-qlog-multipath` (Dec 1, 2026), and `noq` powering `iroh >= 0.96` with `picoquic` interop testing.
- **Vendor Claims**: `TQUIC` throughput benchmark comparisons are self-published by Tencent; `noq` notes its multipath API is still young.
- **Speculation / Open Questions**: Timeline for mainline `quinn` adopting RFC 10069 or browser WebTransport exposing multipath path-status hints.

## Primary Citations

- [RFC 10069: Managing Multiple Paths for a QUIC Connection — RFC Editor](https://www.rfc-editor.org/info/rfc10069/)
- [History for RFC 10069 — IETF Datatracker](https://datatracker.ietf.org/doc/rfc10069/history/)
- [draft-ietf-quic-multipath-21 — IETF Datatracker](https://datatracker.ietf.org/doc/html/draft-ietf-quic-multipath-21)
- [QLOG Extensions for Multiple Paths in QUIC (`draft-huitema-quic-qlog-multipath`) — IETF Datatracker](https://datatracker.ietf.org/doc/draft-huitema-quic-qlog-multipath/)
- [noq, noq, who's there? Introducing n0's QUIC Implementation — Iroh Blog](https://www.iroh.computer/blog/noq-announcement)
- [noq (`iroh-quinn`) Repository — GitHub](https://github.com/zakura-core/iroh-quinn)
- [Quinn vs TQUIC: QUIC Implementations Comparison (2026) — FAUN](https://faun.dev/toolbox/quinn-vs-tquic/)
- [QUIC Connection Migration Challenges Traditional Flow Assumptions — Aaron Stovall](https://aaronstovall.com/blog/quic-connection-migration-challenges-traditional-flow-troubleshooting-assumptions/)
