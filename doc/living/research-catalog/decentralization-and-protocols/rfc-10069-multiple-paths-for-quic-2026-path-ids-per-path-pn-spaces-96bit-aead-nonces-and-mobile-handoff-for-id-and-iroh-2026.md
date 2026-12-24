# `RFC 10069` — Multiple Paths for QUIC (`2026`): Path IDs, Per-Path Packet Number Spaces, 96-Bit AEAD Nonces & Mobile/Edge Handoff for `id` and `iroh`

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b050`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [`quinn-rs` QUIC Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [QUIC GSO/GRO, ECN & Multipath Tuning in Rust](./quic-gso-gro-ecn-and-multipath-tuning-in-rust-starter.md)
  - [`wtransport` `0.6`–`0.7.2` Rust WebTransport over HTTP/3](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
  - [Iroh `1.0` & `iroh-blobs` Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [Starter: `RFC 10069` Multipath QUIC `PATH_STATUS` & Wi-Fi/Cellular Handoff for `id`](./starter-rfc-10069-multipath-quic-path-status-and-iroh-wifi-cellular-handoff-for-id-2026.md)

## 1. Executive Summary

In 2026, the IETF QUIC Working Group finalized `draft-ietf-quic-multipath` (through `-21`, March 17, 2026) as Standards Track **`RFC 10069` ("Multiple Paths for QUIC")** ([IETF Datatracker `draft-ietf-quic-multipath-21`](https://datatracker.ietf.org/doc/html/draft-ietf-quic-multipath-21), [`-16`](https://datatracker.ietf.org/doc/draft-ietf-quic-multipath/16/)). Unlike RFC 9000's single-active-path connection migration (which tears down the old path once a peer switches interfaces), `RFC 10069` enables simultaneous use of multiple network paths (e.g., Wi-Fi + 5G, or direct LAN + relay) within a single QUIC connection via explicit monotonically increasing `Path ID`s and independent per-path 1-RTT packet number spaces.

## 2. Protocol Architecture & Wire Mechanics (`RFC 10069`)

Verified directly from [IETF Datatracker (`draft-ietf-quic-multipath-21` → `RFC 10069`)](https://datatracker.ietf.org/doc/html/draft-ietf-quic-multipath-21):

- **Explicit `Path ID`s & Per-Path Packet Number Spaces**:
  - Negotiated via the `initial_max_path_id` transport parameter (`Path ID 0` is the initial path, including `preferred_address`).
  - Path IDs increase monotonically and are **never reused**—preventing stale packet replays across abandoned paths.
  - Each `Path ID` maintains its own 1-RTT packet number space starting at `0`, eliminating false packet-loss detection when two paths have divergent RTTs (e.g., 15 ms Wi-Fi vs. 65 ms LTE).
- **96-Bit Path-And-Packet-Number AEAD Nonce**:
  - After handshake completion, AEAD nonces are constructed as `N(12) = IV(12) XOR PPN(96 bits)` (left-padded with zeros if the IV exceeds 96 bits).
  - **Cryptographic constraint**: AEAD ciphers with nonce lengths `< 12 bytes` are forbidden with QUIC multipath.
- **Dedicated Path-Management Frames**:
  - `PATH_ACK`: Acknowledges 1-RTT packets scoped to a specific `Path ID` (standard `ACK` still applies to 0-RTT/1-RTT when operating single-path on `Path ID 0`; `PATH_ACK` for abandoned paths is silently ignored).
  - `PATH_ABANDON`: Explicitly closes a path with 62-bit QUIC transport error codes; repeated if lost, and any remaining unacknowledged packets on the abandoned path are treated as lost.
  - `PATH_STATUS_AVAILABLE` / `PATH_STATUS_BACKUP`: Express active vs. standby path preferences using a **shared per-path sequence number space** so out-of-order status frames arriving across different paths are safely discarded.
  - `PATH_NEW_CONNECTION_ID`, `PATH_RETIRE_CONNECTION_ID`, `MAX_PATH_ID`, `PATHS_BLOCKED`, and `PATH_CIDS_BLOCKED`: Manage per-path CID rotation and flow control without triggering spurious stateless resets.

## 3. Non-Goals, Failure Modes & Trade-Offs

- **Scheduler & Address Discovery Are Intentionally Out of Scope**: `RFC 10069` specifies wire framing and path lifecycle only—it does **not** standardize peer address discovery (left to ICE/Iroh relay signaling) or packet scheduling (min-RTT vs. redundant duplication vs. backup failover).
- **Failed Path Validation Consumes the `Path ID`**: If path initiation validation fails, the endpoint MUST explicitly close the path (`PATH_ABANDON`) because the `Path ID` cannot be recycled; rapid flaky-interface flapping without backoff can exhaust `MAX_PATH_ID` budgets.
- **Connection Closure**: `CONNECTION_CLOSE` remains unchanged and may be sent on any open path, with draining persisting for at least `3 * PTO`.

## 4. Concrete Relevance to `developing-today/code` (`id`, `iroh`, `fleet`)

- **Seamless Mobile & Edge Handoff (`id` Android + `iroh`)**: Keeping a backup relay or cellular path marked `PATH_STATUS_BACKUP` while driving bulk sync over Wi-Fi (`PATH_STATUS_AVAILABLE`) enables zero-stall handoffs when walking out of Wi-Fi range—far smoother than RFC 9000 reactive migration.
- **Homelab / Multi-WAN `fleet` Links**: Multi-homed `fleet` nodes can keep direct WireGuard/LAN and WAN paths active simultaneously under one authenticated QUIC session as `quinn` / `iroh` align their multipath transport implementations with `RFC 10069`.
