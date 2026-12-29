# Research Supplement: RFC 7692 -- WebSocket `permessage-deflate` Compression & Memory Controls

- **Batch**: `21513-b140` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B184`-`B186`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the WebSocket Per-Message Compression Extension (`permessage-deflate`) framing rules, DEFLATE sync-flush tail stripping, and LZ77 sliding-window memory-control parameters from [RFC 7692: Compression Extensions for WebSocket](https://www.rfc-editor.org/info/rfc7692/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Framing Rules & DEFLATE Tail Stripping

- **RSV1 (`Per-Message Compressed`) Bit**: `permessage-deflate` uses the `RSV1` header bit on the **first frame** of a compressed data message to signal compression. An endpoint **MUST NOT** set the `Per-Message Compressed` bit on control frames (`Ping`, `Pong`, `Close`) or on non-first fragments of a fragmented data message; receiving such a frame requires failing the WebSocket connection.
- **Compression Algorithm & 4-Octet Tail Removal**: To compress a message, the sender runs DEFLATE (RFC 1951), ensures the output ends with an empty uncompressed DEFLATE block (`BTYPE = 00`, typically via `Z_SYNC_FLUSH`), and **removes the trailing 4 octets `0x00 0x00 0xff 0xff`** before framing.
- **Decompression Algorithm**: On receipt of a compressed message, the receiver **appends the 4 octets `0x00 0x00 0xff 0xff`** to the payload tail and feeds the byte stream to DEFLATE, then unsets `RSV1` to `0` before delivering the decompressed payload upstream.

### 2.2 Negotiation Parameters for Per-Connection Memory Bounds

RFC 7692 defines four `Sec-WebSocket-Extensions` parameters to bound per-connection LZ77 compressor/decompressor state:

- **`server_no_context_takeover` / `client_no_context_takeover`** (valueless): Instructs the respective sender to reset its LZ77 sliding window after every message so neither side must retain per-connection compression history between messages.
- **`server_max_window_bits` / `client_max_window_bits`** (integer `8`-`15`, default `15`): Caps the LZ77 sliding window to `2^w` bytes (`256` bytes to `32 KiB`). In practice, standard `zlib` rejects window bits `8` (or promotes `8` to `9`, i.e., `512` bytes) in raw DEFLATE mode, so implementations commonly clamp the negotiated floor to `9`.
- **Security Consideration (CRIME/BREACH Risk)**: Combining history-based compression (context takeover) with TLS over messages mixing attacker-controlled input and sensitive tokens exposes side-channel length leaks; disabling compression or enforcing `no_context_takeover` on sensitive endpoints mitigates cross-message leakage.

## 3. Architecture & Operational Guardrails

| Hazard                                                         | Root Cause                                                                                                             | Guardrail                                                                                                                                |
| -------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| High RAM consumption at 100k+ concurrent WebSocket connections | Defaulting to `max_window_bits=15` with context takeover enabled retains per-connection LZ77 state across idle periods | Negotiate `server_no_context_takeover` and `client_no_context_takeover` (or lower `max_window_bits` to `9`-`12`) on high-fanout gateways |
| Protocol violation disconnects during fragmented sends         | Setting `RSV1=1` on continuation frames or on control frames (`Ping`/`Pong`)                                           | Set `RSV1=1` strictly on the initial data frame of a compressed message and `RSV1=0` on all continuation and control frames              |
| Interop failure with `zlib >= 1.2.9`                           | Advertising or enforcing `max_window_bits=8` when the peer uses raw `zlib`                                             | Use `9`-`15` for negotiated `max_window_bits` values and explicitly test `0x00 0x00 0xff 0xff` sync-flush round trips                    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7692: Compression Extensions for WebSocket -- RFC Editor](https://www.rfc-editor.org/info/rfc7692/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Protocol violation disconnects during fragmented sends | Setting `RSV1=1` on continuation frames or on control frames (`Ping`/`Pong`) | Set `RSV1=1` strictly on the initial data frame of a compressed message and `RSV1=0` on all continuation and control frames |
  | Interop failure with `zlib >= 1.2.9` | Advertising or enforcing `max_window_bits=8` when the peer uses raw `zlib` | Use `9`-`15` for negotiated `max_window_bits` values and explicitly test `0x00 0x00 0xff 0xff` sync-flush round trips |
