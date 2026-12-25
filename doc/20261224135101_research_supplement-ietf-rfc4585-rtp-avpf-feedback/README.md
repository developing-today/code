# Research Supplement: IETF RFC 4585 -- Extended RTP Profile for RTCP-Based Feedback (`RTP/AVPF`)

- **Track / Cells**: Track C (`C838-C840`)
- **Batch**: `21513-b634` (`offset-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://www.rfc-editor.org/info/rfc4585
- **Companion Simulation Reference**: https://www.rfc-editor.org/info/rfc4586/

## Overview

IETF RFC 4585 (J. Ott, S. Wenger, N. Sato, C. Burmeister, and J. Rey, July 2006, Proposed Standard) defines the Extended RTP Profile for RTCP-Based Feedback (`RTP/AVPF`), building on RTP (RFC 3550) and the minimal-control Audio-Visual Profile (`RTP/AVP`, RFC 3551). Whereas standard AVP enforces a minimum RTCP reporting interval that delays receiver feedback, AVPF relaxes timing rules to let receivers send timely early or immediate feedback packets (such as Generic NACK and Picture Loss Indication) while preserving overall RTCP bandwidth bounds.

## Timing Rules and Bandwidth Discipline

- **5% RTCP Bandwidth Cap**: AVPF preserves the RFC 3550 constraint that aggregate RTCP traffic stays within the allocated RTCP bandwidth share (typically 5% of session bandwidth), preventing feedback implosion in both unicast and multicast groups.
- **Early and Immediate Modes**: Receivers may transmit an early RTCP feedback packet between regular scheduled reports (`T_rr`) when a loss or media event occurs, governed by feedback suppression and dithering (`T_dither_max`, which is `0` in unicast sessions and scales with `T_rr` in multicast).
- **Backward Compatibility with AVP**: AVP and AVPF participants can coexist within the same RTP session without interfering with each other's reporting intervals or exceeding session RTCP bandwidth budgets (validated in RFC 4586 simulations).

## Feedback Message Framework and Extensibility

- Defines the common RTCP feedback packet header format for transport-layer feedback (such as Generic NACK) and payload-specific feedback (such as PLI), as well as SDP signaling to negotiate feedback types per session.
- Serves as the foundational transport framework for downstream extensions including Codec Control Messages (RFC 5104) and Reduced-Size RTCP (RFC 5506).
