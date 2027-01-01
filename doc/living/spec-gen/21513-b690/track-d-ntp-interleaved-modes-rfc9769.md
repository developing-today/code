# RFC 9769: NTP Interleaved Modes

- **Track / Cells**: Track D (`D913-D915`)
- **Batch**: `21513-b690` (`offset-producer-seat`)
- **Primary Source**: [RFC 9769](https://www.rfc-editor.org/info/rfc9769/) -- M. Lichvar, A. Malhotra, IETF NTP WG, May 2025, Proposed Standard; updates RFC 5905 (DOI `10.17487/RFC9769`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Motivation and Implicit Negotiation

RFC 9769 updates NTPv4 (RFC 5905) by defining **interleaved client/server**, **interleaved symmetric**, and **interleaved broadcast** modes. In basic mode, a server must stamp the transmit timestamp before sending the packet (typically in user space), missing more accurate kernel/driver, MAC, or PHY hardware transmit timestamps that only become available _after_ transmission.

Interleaved modes deliver the post-transmission timestamp of the _previous_ packet in the _next_ packet without altering the NTPv4 header format or introducing extension fields:

- Negotiation is implicit via the `Origin` and `Transmit` timestamp fields.
- Implementations supporting interleaved modes MUST also support basic mode.
- Both servers and clients supporting interleaved mode MUST NOT send a packet whose `Transmit` timestamp equals its `Receive` timestamp (e.g., increment transmit timestamp by 1 unit, ~0.25 ns, or regenerate) so receivers can unambiguously distinguish basic from interleaved responses.

## 2. Interleaved Client/Server Mode

- **Basic vs. Interleaved Fields**:
  - Basic client request: `Origin = last_server_tx` (or `0` on first request). Basic server response: `Origin = client_tx`, `Tx = current_response_tx`.
  - Interleaved client request: `Origin = last_server_rx`. Interleaved server response: `Origin = client_rx`, `Tx = previous_server_response_tx` (whose `Rx` matched the request's `Origin`).
- **Server State & Conditions**: Servers save pairs of local `(Rx, Tx)` timestamps (evicting old entries via a bounded queue; MAY separate by IP address but SHOULD NOT separate by UDP port per RFC 9109). A server MUST NOT respond in interleaved mode unless:
  1. The request's `Rx != Tx`, and
  2. The request's `Origin` matches a saved local `Rx` timestamp (which MUST NOT be reused after emitting an interleaved response).
     Otherwise, the server MUST respond in basic mode (if it responds) while saving the new `(Rx, Tx)` pair for the next exchange.
- **Modified Client Tests**:
  1. **Duplicate check**: Compare _both_ `Rx` and `Tx` timestamps so a valid interleaved response sharing a `Tx` timestamp with a preceding basic response is not dropped.
  2. **Bogus check**: Compare response `Origin` against both request `Tx` (basic mode) and request `Rx` (interleaved mode). Do NOT overwrite NTP state on invalid responses.
- **Offset and Delay Timestamp Sets**:
  - **Set 1 (RECOMMENDED for delay-filtered clients)**: `T1 = prev_req_tx`, `T2 = prev_resp_rx`, `T3 = latest_resp_tx`, `T4 = prev_resp_rx_local`.
  - **Set 2 (more current offset, higher frequency-error sensitivity on delay)**: `T1 = latest_req_tx`, `T2 = latest_resp_rx`, `T3 = latest_resp_tx`, `T4 = prev_resp_rx_local`.

## 3. Interleaved Symmetric Mode

Because interleaved symmetric mode does not fully interoperate with non-supporting peers, it SHOULD be disabled by default and explicitly enabled per active symmetric association. Peer A MUST NOT send an interleaved packet to Peer B unless all three conditions hold:

1. Peer A has an active association with Peer B configured for interleaved mode, OR Peer A has received at least one valid interleaved packet from Peer B.
2. Peer A has not transmitted a packet to Peer B since receiving the last valid packet from Peer B.
3. The previous packet Peer A sent to Peer B was the sole response to a packet received from Peer B.

Symmetric passive responders without an association process requests like an interleaved server.

## 4. Interleaved Broadcast Mode

A broadcast server places the current packet's transmit timestamp in `Tx` and the previous packet's post-transmission timestamp in `Origin` (compatible with basic broadcast clients that ignore `Origin`). Interleaved clients:

- MUST check `Origin != 0` to detect interleaved broadcast packets.
- SHOULD compare `Origin` with the previous packet's `Tx` to detect packet loss; if the delta exceeds a configured bound (e.g., 1 second), the packet SHOULD NOT be used in interleaved mode.
- Compute offset from the received `Origin` and the previous packet's local receive timestamp, and SHOULD measure network delay using interleaved client/server mode.

## 5. Security and Error Resilience

- **No IANA actions** (Section 7).
- **Timestamp Randomization & Non-Leakage**: Clients and peers SHOULD NOT leak receive timestamps to other peers (e.g., in the reference timestamp field) and SHOULD randomize all bits of `Rx` and `Tx` timestamps in requests to harden against off-path origin-cookie guessing.
- **State Eviction DoS**: Attackers can flood servers to evict saved `(Rx, Tx)` pairs and force fallback to basic mode; clients MUST NOT rely on servers always answering in interleaved mode.
- **Uniqueness**: Servers SHOULD ensure saved `Rx` and `Tx` timestamps are unique across the retention window to prevent false interleaved matches.

## 6. Verification Contract (Landing Side)

This document is strictly additive and docs-only (`compiled_by_producer: false`). Landing verification should confirm:

1. Markdown formatting, strict ASCII encoding, and accurate RFC 9769 mode preconditions and timestamp-set definitions.
2. Zero unintended edits outside `doc/living/spec-gen/21513-b690/track-d-ntp-interleaved-modes-rfc9769.md`.

## 7. Schedule Registry Cross-Reference

Recurring schedule ownership and drift governance are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (verified at `82fc60566434`; Surface 4 covers all 96 scheduled workflows in `.github/workflows/`):

- [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`): scheduled at `17 8 * * *` (UTC) with `workflow_dispatch`.
- [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`): scheduled at `17 7 * * *` (UTC) with `workflow_dispatch`.
- [`id-docs.yml`](../../../../.github/workflows/id-docs.yml) (`name: id docs`): scheduled at `17 7 * * *` (UTC) with `workflow_dispatch`.
