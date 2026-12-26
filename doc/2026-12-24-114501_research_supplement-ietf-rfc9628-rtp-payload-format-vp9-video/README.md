# Research Supplement: IETF RFC 9628 RTP Payload Format for VP9 Video

- Batch: `21513-b645` (`code-producer-seat`)
- Track / Cells: Track C (`C853-C855`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://www.rfc-editor.org/info/rfc9628/
- Related Subject Index: https://www.rfc-editor.org/subjects/vp9/

## Overview

IETF RFC 9628 (Proposed Standard, March 2025, J. Uberti, S. Holmer, M. Flodman,
D. Hong, and J. Lennox) specifies the RTP payload format for VP9 video. It
supports both simple point-to-point low-bitrate streams and multi-party video
conferencing with temporal and spatial scalability.

## Core Specification Points

1. **Media Type and RTP Clock Rate**: Registers media type `video/vp9` in the
   IANA RTP Payload Format Media Types registry (`a=rtpmap` encoding name
   `VP9`) with a fixed RTP timestamp clock rate of `90000` Hz.
2. **Scalability Modes**: Supports both flexible mode (explicit per-frame
   reference picture indices in the payload descriptor) and non-flexible mode
   (predefined Scalability Structure / SS metadata describing spatial layers,
   temporal layers, and inter-layer dependencies for SFU forwarding).
3. **VP9 Payload Descriptor Flags**: Carries compact header bits (`I` picture
   ID, `P` inter-picture predicted layer frame, `L` layer indices, `F` flexible
   mode, `B`/`E` start/end of a frame, `V` scalability structure present, `Z`
   not a reference frame for upper spatial layers) so selective forwarding
   units can route or drop layers without decrypting or decoding the VP9
   bitstream.
4. **SDP `a=fmtp` Parameters**: Defines optional parameters `max-fr` (maximum
   frame rate in frames per second), `max-fs` (maximum frame size in
   macroblocks), and `profile-id` (VP9 coding profile 0-3). When an endpoint is
   willing to receive VP9 media, both `max-fr` and `max-fs` MUST be provided in
   SDP signalling.

## Implementation Notes for Protocol Specs

- Pair VP9 RTP packetization checks with companion RFC 9626 (Video Frame
  Marking RTP Header Extension, March 2025) when inspecting SFU forwarding
  metadata.
- Enforce strict bounds on optional 7-bit vs. 15-bit PictureID (`M` bit) and
  validate `B`/`E` framing flags on packet reassembly to avoid truncated
  superframes.
