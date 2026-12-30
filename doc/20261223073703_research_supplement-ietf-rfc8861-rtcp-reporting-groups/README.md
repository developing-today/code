# IETF RFC 8861: Sending Multiple RTP Streams in a Single RTP Session -- RTCP Reporting Groups

- **Batch**: `21513-b586` (`Track B`, cells `B778-B780`)
- **Primary Reference**:
  - IETF RFC 8861 (Standards Track, January 2021, J. Lennox, M. Westerlund, Q. Wu, C. Perkins): `https://www.rfc-editor.org/info/rfc8861/`

## Scope and Problem Addressed

When a single endpoint sends multiple simultaneous RTP streams (distinct SSRCs) within one RTP session -- for example, under SDP BUNDLE (`RFC 8843`) and multi-media RTP (`RFC 8860`) -- standard `RFC 3550` rules require _every_ local SSRC to emit its own RTCP Reception Reports (RR) for all remote SSRCs. Because co-located SSRCs at the same endpoint share the same network path and observe identical reception quality, emitting redundant reception reports per SSRC wastes RTCP bandwidth (for instance, with three co-located SSRCs, two-thirds of reception reports are redundant).

RFC 8861 defines **RTCP Reporting Groups**, allowing co-located SSRCs to elect one or more **reporting sources** that send RTCP reception quality reports on behalf of the entire group, freeing RTCP bandwidth for more frequent reporting without losing telemetry.

## Protocol Mechanisms and IANA Registrations

RFC 8861 introduces two RTCP extensions plus SDP signaling:

| Extension / Registry Item | Type / Registry                                                | Purpose                                                                                                             |
| ------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `RGRP`                    | RTCP SDES Item (`Reporting Group Identifier`)                  | Sent by the reporting source(s) in RTCP SDES packets to identify the RTCP Reporting Group.                          |
| `RGRS`                    | RTCP Control Packet Type (`Reporting Group Reporting Sources`) | Sent by non-reporting member SSRCs of a Reporting Group to identify which SSRC(s) act as their reporting source(s). |
| SDP `att-field`           | SDP Attribute                                                  | Signals support and parameters for RTCP Reporting Groups during session negotiation (Section 3.6).                  |

## Failover, Feedback Profiles, and Middlebox Rules

1. **Reporting Source Departure and Failover**: If a designated reporting source leaves the RTP session (either explicitly via an RTCP `BYE` packet or implicitly via `RFC 3550` Section 6.3.7 timeout), the remaining members of the Reporting Group MUST elect another reporting source (if one exists) to resume reporting on remote SSRCs, preventing blind spots in congestion control and loss feedback.
2. **AVPF and RTCP XR Interaction**: RFC 8861 specifies how Reporting Groups interact with the `RTP/AVPF` feedback profile (Section 3.3) and RTCP Extended Report (`XR`) packets (Section 3.4) so media-specific feedback remains properly attributed while suppressing duplicate reception statistics.
3. **Middlebox SSRC Rewriting Requirement**: Any RTP middlebox (such as an SFU or translator) that rewrites SSRC values in forwarded RTP and RTCP packets MUST apply matching SSRC rewrites inside RTCP SDES packets carrying `RGRP` items and inside RTCP `RGRS` packets so receivers can still correlate group membership with rewritten SSRCs.

## Operational Takeaways

For WebRTC and multi-stream conferencing endpoints multiplexing audio, video, simulcast layers, and RTX streams over a single RTP session, implementing RFC 8861 Reporting Groups substantially reduces RTCP overhead while preserving timely per-endpoint reception statistics -- provided any intermediate SFU translates `RGRP`/`RGRS` SSRC references consistently.
