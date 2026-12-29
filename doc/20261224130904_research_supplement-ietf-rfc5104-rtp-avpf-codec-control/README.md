# Research Supplement: IETF RFC 5104 -- Codec Control Messages in the RTP AVPF Profile

- **Track / Cells**: Track B (`B838-B840`)
- **Batch**: `21513-b633` (`code-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://www.rfc-editor.org/info/rfc5104/

## Overview

IETF RFC 5104 (S. Wenger, U. Chandra, M. Westerlund, and B. Burman, February 2008, Proposed Standard) defines RTCP feedback extensions for codec control within the Extended RTP Profile for RTCP-Based Feedback (AVPF, RFC 4585). Carrying these messages on the media path over RTCP allows Multipoint Control Units (MCUs) that separate signaling from media processing, as well as point-to-point calls and small multicast sessions, to coordinate video encoder behavior under AVPF congestion-safe timing rules.

## Defined Codec Control Messages

- **Full Intra Request (FIR)**: Requests that a video sender transmit a decoder refresh point (an intra-coded refresh frame) as soon as possible, distinct from Picture Loss Indication (PLI) which reports lost pictures.
- **Temporary Maximum Media Stream Bit Rate Request / Notification (TMMBR / TMMBN)**: Allows a receiver or translator to request a temporary upper bound on media stream bit rate (plus packet overhead) and lets the sender notify participants of the currently active bounding set.
- **Temporal-Spatial Trade-off Request / Notification (TSTR / TSTN)**: Signals receiver preferences between frame rate (temporal resolution) and picture fidelity (spatial resolution) and reports the encoder's active setting.
- **ITU-T Rec. H.271 Video Back Channel Message (VBCM)**: Conveys codec-specific H.271 video back-channel feedback over AVPF.

## Timing, Reliability, and Multicast Constraints

- All messages inherit RTCP bandwidth and timing controls from RFC 3550 and RFC 4585 to prevent RTCP feedback storms.
- Signaling setup negotiates each feedback function per RTP session.
- Because RTCP transport is unreliable, RFC 5104 specifies per-message reactions to packet loss (for example, repeating FIR if no decoder refresh point arrives in the bitstream).
- In multicast environments, receivers may observe inconsistent feedback semantics; RFC 5104 defines per-message handling and mandates that H.271 VBCM MUST NOT be used in multicast except in restricted cases.
