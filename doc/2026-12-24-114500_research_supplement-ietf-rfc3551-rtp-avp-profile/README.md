# Research Supplement: IETF RFC 3551 (STD 65) RTP/AVP Profile

- Batch: `21513-b645` (`code-producer-seat`)
- Track / Cells: Track B (`B853-B855`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://www.rfc-editor.org/info/rfc3551/

## Overview

IETF RFC 3551 (STD 65, July 2003, H. Schulzrinne and S. Casner) defines the
RTP Profile for Audio and Video Conferences with Minimal Control (RTP/AVP).
It obsoletes RFC 1890 and serves as the baseline profile paired with RFC 3550
for real-time audio and video sessions without mandatory floor control or
complex session negotiation.

## Core Specification Points

1. **Fixed RTP Data Header Conventions**: Uses the standard 12-byte fixed RTP
   header defined in RFC 3550 with a single marker (`M`) bit. For audio
   streams, the marker bit indicates the start of a talkspurt after silence
   suppression; for video streams, it marks the last packet of a frame.
2. **Static and Dynamic Payload Types**: Section 6 assigns static payload type
   numbers (0-34) for widely deployed legacy audio and video encodings (such as
   PCMU = 0, GSM = 3, G723 = 4, DVI4 = 5/6, LPC = 7, PCMA = 8, G722 = 9,
   L16 = 10/11, QCELP = 12, CN = 13, MPA = 14, G728 = 15, G729 = 18,
   CelB = 25, JPEG = 26, nv = 28, H261 = 31, MPV = 32, MP2T = 33, H263 = 34)
   and reserves 96-127 for dynamic payload types negotiated out-of-band (for
   example via SDP `a=rtpmap`).
3. **RTCP Bandwidth and Port Conventions**: Recommends allocating 5% of total
   session bandwidth to RTCP (split 25% to active senders and 75% to receivers
   when senders are <= 25% of participants) and historically pairs an even UDP
   port for RTP with the next higher odd port for RTCP unless RTP/RTCP
   multiplexing (RFC 5761) is negotiated.
4. **Standard Encoding Names and Clock Rates**: Establishes canonical RTP
   clock rates (such as 8000 Hz for narrowband telephony audio, 44100 Hz for
   CD-rate L16, and 90000 Hz for video codecs) and payload framing guidance for
   implementors.

## Implementation Notes for Protocol Specs

- Treat static payload type bindings as profile-specific to `RTP/AVP` (and
  profiles that explicitly inherit it, such as `RTP/SAVP` and `RTP/AVPF`).
- Always validate that dynamic payload types in the 96-127 range are bound via
  signalling before demultiplexing media frames.
- Preserve the distinction between RTP timestamp clock rate (ticks per second)
  and audio sample rate (notably G.722 uses an 8000 Hz RTP clock rate despite
  16000 Hz audio sampling for historical RFC 1890 compatibility).
