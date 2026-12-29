# Research Supplement: IETF RFC 7741 RTP Payload Format for VP8 Video

- Batch: `21513-b647` (`code-producer-seat`)
- Track / Cells: Track C (`C856-C858`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://www.rfc-editor.org/info/rfc7741/

## Overview

IETF RFC 7741 (Standards Track, March 2016, P. Westin, H. Lundin, M. Glover,
J. Uberti, and F. Galligan) defines the RTP payload format for VP8 video. It
recommends pairing with RTP/AVPF (RFC 4585) feedback mechanisms such as RPSI
(Reference Picture Selection Indication) and SLI (Slice Loss Indication) to
recover gracefully from packet loss.

## Core Payload Descriptor Fields

1. **Mandatory First Octet (`X | R | N | S | R | PID`)**:
   - `X`: Extended control bits present. If `X = 0`, no extension octet or
     `I`/`L`/`T`/`K` fields are permitted.
   - `N`: Non-reference frame flag (`1` means the frame can be dropped without
     affecting decoding of past or future frames).
   - `S`: Start of VP8 partition (`1` for the first packet of a new partition,
     and MUST be `1` for the first packet of each encoded frame).
   - `PID` (3 bits, 0-7): Partition index. The first VP8 partition (modes and
     motion vectors) MUST be labeled `PID = 0`.
   - `R` / `RSV`: Reserved bits MUST be set to `0` by senders and MUST be
     ignored by receivers.
2. **Optional Extension Fields (`I`, `L`, `T`, `K`)**:
   - `I` (`PictureID`): Optional 7-bit or 15-bit picture identifier.
   - `L` (`TL0PICIDX`): 8-bit running index for temporal base-layer frames
     (`TID = 0`), wrapping after 255.
   - `T` (`TID`/`Y`) and `K` (`KEYIDX`): Share the `TID/Y/KEYIDX` octet when
     either `T = 1` or `K = 1` (`TID` is 2-bit temporal layer index; `KEYIDX`
     is 5-bit key-frame running index wrapping after 31). If only one of `T` or
     `K` is set, the receiver MUST ignore the unset sub-field.

## Implementation Notes for Media Packetizer Specs

- Abandon all packets in an incomplete VP8 partition upon detecting packet loss
  within that partition, while still forwarding complete partitions (especially
  `PID = 0` when intact) to the decoder.
- Validate `X`, `I`, `L`, `T`, and `K` header-length bounds before reading VP8
  payload octets to prevent out-of-bounds buffer reads on malformed packets.
