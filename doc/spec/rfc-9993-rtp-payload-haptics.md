# RFC 9993: RTP Payload Format for Haptics

- **Document:** [RFC 9993](https://www.rfc-editor.org/info/rfc9993/)
- **DOI:** `10.17487/RFC9993`
- **Status:** Proposed Standard (IETF Standards Track)
- **Date:** May 2026
- **Working Group / Area:** AVTCORE / Web and Internet Transport (WIT)
- **Authors:** HS Yang (InterDigital), X. de Foy (InterDigital)
- **Relationships:** Updates RFC 9695; Based on ISO/IEC 23090-31:2025 (MPEG-I Haptics Coding, `.hmpg` / MIHS format)

## 1. Purpose and Scope

RFC 9993 specifies the Real-time Transport Protocol (RTP) payload format for streaming MPEG-I Haptics Bitstreams (MIHS, `.hmpg`, ISO/IEC 23090-31:2025), registers the `haptics` top-level SDP media type token, and updates the `haptics/hmpg` media subtype registration from RFC 9695 with streaming format parameters and Offer/Answer rules.

## 2. RTP Header Usage and 1-Byte Payload Header

### 2.1 RTP Header Fields (Section 5.1)

- **Marker (`M`) bit:** SHOULD be set to `1` on the first non-silent packet transmitted after a period of haptic silence (signaling jitter-buffer adaptation and actuator washout opportunities); MUST be set to `0` on all other packets.
- **Timestamp (`TS`):** 32-bit sampling instant in haptic clock ticks (typically 8000 Hz, signaled via `a=rtpmap`).
- **Payload Type (`PT`):** Dynamic payload type negotiated out of band (e.g., SDP).

### 2.2 Haptics Payload Header (Section 5.2)

Every RTP payload begins with an 8-bit Haptics Payload Header:

```text
 0 1 2 3 4 5 6 7
+-+-+-+-+-+-+-+-+
|D|  UT |   L   |
+-+-+-+-+-+-+-+-+
```

- **`D` (1 bit):** Dependency flag. `0` = independent / synchronization point; `1` = dependent / non-sync unit.
- **`UT` (3 bits):** Unit Type (Table 1).
- **`L` (4 bits):** MIHS Layer priority (`0` = highest priority and default).

## 3. Payload Structures (Section 5.3, Table 1)

| `UT` | Payload Structure                     | Key Semantics                                                                                                                                       |
| ---- | ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Unassigned                            | Reserved / invalid for current format.                                                                                                              |
| `1`  | Initialization MIHS Unit              | Always independent (`D=0`); carries decoder configuration and serves as refresh point.                                                              |
| `2`  | Temporal MIHS Unit                    | Time-varying haptic signal with positive duration.                                                                                                  |
| `3`  | Spatial MIHS Unit                     | Always independent (`D=0`), zero duration; conveys spatial/scene metadata.                                                                          |
| `4`  | Silent MIHS Unit                      | Positive duration representing explicit haptic silence.                                                                                             |
| `5`  | STAP (Single-Time Aggregation Packet) | Aggregates multiple MIHS units sharing one timestamp; each entry is `16-bit size` followed by the MIHS unit bytes.                                  |
| `6`  | MTAP (Multi-Time Aggregation Packet)  | Aggregates MIHS units across timestamps; each entry is `16-bit size`, `16-bit TS Offset` (earliest unit MUST have offset `0`), and MIHS unit bytes. |
| `7`  | FU (Fragmentation Unit)               | Fragments a single oversized MIHS unit across consecutive ascending RTP sequence numbers.                                                           |

### 3.1 Fragmentation Unit (FU) Header

When `UT = 7`, a 1-byte FU Header immediately follows the Haptics Payload Header:

```text
 0 1 2 3 4 5 6 7
+-+-+-+-+-+-+-+-+
|S|E| RSV | UT  |
+-+-+-+-+-+-+-+-+
```

- **`FUS` (`S`, 1 bit):** Start of fragmented MIHS unit.
- **`FUE` (`E`, 1 bit):** End of fragmented MIHS unit. `FUS = 1` AND `FUE = 1` in the same packet is invalid.
- **`RSV` (3 bits):** MUST be `0` on transmission and ignored on reception.
- **`UT` (3 bits):** Unit Type of the fragmented MIHS unit.
- **Fragmentation invariants:** Fragments MUST be sent with consecutive ascending RTP sequence numbers, MUST NOT nest FUs/STAPs/MTAPs, and MUST keep the 1-byte Haptics Payload Header unchanged across all fragments of a unit.

## 4. Streaming Guidance, SDP Registration, and Offer/Answer

- **Streaming & Refresh (Section 5.4):** Senders SHOULD use constant or low-variability unit durations to stabilize playout buffers. Receivers MAY issue RTCP Full Intra Request (FIR, RFC 5104) to request an Initialization MIHS Unit as a decoder refresh point.
- **SDP Media Registration (Section 6-7):**
  - Registers top-level SDP `media` token `haptics` (`m=haptics`, `a=rtpmap:<pt> hmpg/<clock-rate>`).
  - Updates `haptics/hmpg` with 11 optional, unquoted, case-insensitive (lowercase) `a=fmtp` parameters:
    - `ver` (default `"2025"`)
    - `profile` (`"simple-parametric"` or `"main"`, default `"main"`)
    - `lvl` (`1` or `2`, default `2`)
    - `maxlod` (maximum level of detail)
    - `avtypes` (`Vibration`, `Pressure`, `Temperature`, `Custom`)
    - `modalities`
    - `bodypartmask` (32-bit bitmask)
    - `maxfreq`, `minfreq` (frequency bounds)
    - `dvctypes` (`LRA`, `VCA`, `ERM`, `Piezo`, `Unknown`)
    - `silencesupp` (`0` or `1`, default `0`)
- **Offer/Answer Rules:** `ver`, `profile`, and `lvl` MUST match symmetrically between Offer and Answer and MUST NOT change mid-session. All other `a=fmtp` parameters are non-binding receiver/sender recommendations. Unknown parameters MUST be ignored.

## 5. Congestion Control and Security Considerations

1. **Congestion Prioritization (Section 8):** Under bandwidth pressure, senders and Media-Aware Network Elements (MANEs) SHOULD prioritize independent units (`D=0`) over dependent units (`D=1`), Initialization units over other units, lower `L` layer values over higher `L` values, and drop Silent MIHS units first. Receivers SHOULD validate embedded MIHS CRC16/CRC32 integrity checks.
2. **Physical Safety & Transport Security (Section 9):** Because haptic actuators exert physical force, vibration, pressure, or heat on users, tampered or injected packets pose direct physical safety hazards. Sessions MUST use authenticated, integrity-protected, and confidential transport (such as SRTP with DTLS/TLS 1.3 per BCP 195, or IPsec ESP with IKEv2).
3. **Parser Bounds & MANEs:** Decoders MUST bounds-check decompressed/parsed MIHS payloads to defend against pathological compressed inputs. MANEs inspecting payload headers require appropriate security context authorization.
