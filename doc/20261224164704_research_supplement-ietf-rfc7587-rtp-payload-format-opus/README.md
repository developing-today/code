# Research Supplement: IETF RFC 7587 -- RTP Payload Format for the Opus Speech and Audio Codec

- **Batch**: `21513-b640` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C847-C849`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - J. Spittka, K. Vos, J.-M. Valin, _RTP Payload Format for the Opus Speech and Audio Codec_, IETF Proposed Standard, June 2015: https://www.rfc-editor.org/info/rfc7587/

## Overview

RFC 7587 specifies the RTP payload format and SDP media subtype registration (`audio/opus`) for transporting Opus-encoded speech and audio packets over RTP. Opus adapts dynamically across narrowband speech through fullband stereo music at bitrates from 6 kbit/s to 510 kbit/s.

## RTP Header and Payload Rules

- **Fixed RTP timestamp clock rate**: Always `48000` Hz (incremented by the number of 48 kHz samples per single mono channel in the packet, regardless of whether the encoder input is mono or stereo or sampled at a lower rate; lower sampling rates are scaled to 48 kHz).
- **Dynamic payload type**: Negotiated out-of-band (e.g., via SDP `a=rtpmap:<pt> opus/48000/2`).
- **Payload framing**: Each RTP packet carries a single Opus packet (which may internally bundle multiple Opus frames per RFC 6716). Opus packets are integer numbers of octets and require no additional RTP payload header or byte-alignment padding.
- **In-band signaling**: Channel count (mono vs. stereo), audio bandwidth, and frame duration are signaled inside the Opus TOC byte, allowing mid-stream adaptation without renegotiation.

## Key SDP `a=fmtp` and Timing Parameters

- **`ptime` / `maxptime`**: Default packetization time is `20` ms; if `ptime` exceeds `maxptime`, `ptime` is ignored.
- **`cbr`** (receive-only preference, default `0`): `0` requests Variable Bitrate (VBR); `1` requests Constant Bitrate (CBR).
- **`useinbandfec`** (receive-only preference, default `0`): Signals whether the receiver can take advantage of Opus in-band Forward Error Correction (LBRR). Receivers MUST still decode packets containing in-band FEC even if `useinbandfec=0`.
- **`usedtx`** (receive-only preference, default `0`): Signals preference for Discontinuous Transmission (DTX). Continuous transmission (`usedtx=0`) is recommended unless bandwidth is severely constrained.
- **`maxplaybackrate` / `sprop-maxcapturerate` / `stereo` / `sprop-stereo` / `maxaveragebitrate`**: Constrain playback/capture bandwidth, stereo rendering preference, and average target bitrate without breaking interoperability.

## Applicability to `developing-today/code`

When implementing or validating WebRTC/RTP audio pipelines and SDP negotiators in `developing-today/code`, enforce the mandatory `48000` Hz RTP clock rate, zero extra payload header framing, and receiver-side tolerance for in-band FEC and dynamic mono/stereo switching per RFC 7587.
