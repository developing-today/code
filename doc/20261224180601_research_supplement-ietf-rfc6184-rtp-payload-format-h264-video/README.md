# Research Supplement: IETF RFC 6184 -- RTP Payload Format for H.264 Video

- **Batch**: `21513-b643` (`code-producer-seat`)
- **Track / Cells**: Track C (`C850-C852`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Y.-K. Wang, R. Even, T. Kristensen, R. Jesup, _RTP Payload Format for H.264 Video_, IETF Proposed Standard, May 2011 (obsoletes RFC 3984): https://www.rfc-editor.org/info/rfc6184/
  - Companion RCDO specification: RFC 6185 (May 2011): https://www.rfc-editor.org/info/rfc6185/

## Overview

RFC 6184 specifies the RTP payload format for carrying "naked" ITU-T H.264 / ISO/IEC MPEG-4 AVC Network Abstraction Layer (NAL) unit streams over RTP (not the Annex B start-code bytestream encapsulation). It obsoletes RFC 3984 and defines the 90 kHz RTP clock rate, NAL unit header fields, packetization modes, and SDP negotiation rules.

## NAL Unit Header & Packet Structures

Every H.264 NAL unit begins with a 1-octet header (`F`, `NRI`, `Type`) that also co-serves as the RTP payload header:

- **`F` (1 bit, `forbidden_zero_bit`)**: `0` indicates no known bit errors or syntax violations; `1` signals potential bit errors/violations.
- **`NRI` (2 bits, `nal_ref_idc`)**: `00` marks non-reference NAL units that can be discarded without compromising inter-picture prediction for reference pictures.
- **`Type` (5 bits)**: Selects between native H.264 NAL units (`1..23`) and RFC 6184 packetization structures:
  1. **Single NAL Unit Packet (`Type 1..23`, Section 5.6)**: Carries exactly one complete NAL unit per RTP packet.
  2. **Aggregation Packets (`STAP-A`, `STAP-B`, `MTAP16`, `MTAP24`, Section 5.7)**: Bundle multiple smaller NAL units into one RTP payload; `STAP-B` and `MTAP*` carry Decoding Order Numbers (`DON`) for interleaved transmission.
  3. **Fragmentation Units (`FU-A` = Type `28`, `FU-B` = Type `29`, Section 5.8)**: Split a single large NAL unit (e.g., an IDR keyframe exceeding MTU) across multiple RTP packets; `FU-B` carries a `DON` in the starting fragment.

## Packetization Modes & SDP Signaling

- **Packetization modes (Section 6)**: Mode `0` (Single NAL Unit mode), Mode `1` (Non-interleaved mode, permitting Single NAL, `STAP-A`, and `FU-A`), and Mode `2` (Interleaved mode, adding `STAP-B`, `MTAP16`, `MTAP24`, and `FU-B` with `DON` reordering).
- **RTP clock rate**: Fixed at `90000` Hz (90 kHz).

## Applicability to `developing-today/code`

When implementing or validating H.264 RTP packetizers/depacketizers in `developing-today/code`, strip Annex B start codes before RTP framing, validate `F` and `NRI` semantics on `FU-A`/`STAP-A`, and enforce allowed NAL unit types per negotiated `packetization-mode`.
