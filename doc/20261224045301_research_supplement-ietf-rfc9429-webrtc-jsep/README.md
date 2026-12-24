# IETF RFC 9429: JavaScript Session Establishment Protocol (JSEP)

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track C (`C814-C816`)
- Batch: `21513-b616` (`offset-producer-seat`)

## Overview

IETF RFC 9429 (_JavaScript Session Establishment Protocol (JSEP)_, J. Uberti, C. Jennings, and E. Rescorla, Ed., April 2024, Proposed Standard) obsoletes RFC 8829 and defines the signaling state machine and Session Description Protocol (SDP) generation/application rules that allow a JavaScript application to control a WebRTC multimedia session through the W3C `RTCPeerConnection` API without coupling the browser to a single signaling wire protocol.

## Core Signaling & Media Semantics

1. **Opaque Session Descriptions & Role Separation**:
   - JSEP requires the engine to distinguish whether each `SessionDescription` is local or remote and whether it is an offer or an answer, while allowing offers to be specified independently of answers.
   - Applications are expected to treat `SessionDescription` objects produced and consumed by `RTCPeerConnection` as opaque blobs rather than manually munging SDP text.
2. **Trickle ICE Candidate Integration**:
   - Remote trickled candidates arrive as `IceCandidate` objects using the `candidate-attribute` SDP syntax (RFC 8839, Section 5.1) and trigger immediate ICE connectivity checks upon delivery to the ICE agent.
   - If a `MID` field is present on a received `IceCandidate`, it MUST be used to identify the target media section; otherwise, the `"m="` section index is used. All fields other than the `"m="` section index are optional, and implementations MUST NOT reject a candidate solely because an optional field is absent.
   - Implementations MUST also accept remote descriptions that omit the `"ice2"` attribute.
3. **Simulcast & Restriction Identifiers (`a=rid`)**:
   - JSEP supports sending multiple simulcast encodings of a `MediaStreamTrack` within a single `"m="` section (while receiving a single encoding per section).
   - Each encoding is labeled with an `"a=rid"` attribute (RFC 8851, Section 4) so individual encodings can be disambiguated within the shared `"m="` section.
4. **Provisional vs. Final Answers & Multi-Leg Setup**:
   - Applications can apply provisional answers (`pranswer`) to begin exchanging media while keeping offer resources reserved, then apply a final answer to release unused resources (for example, in "last-one-wins" forking scenarios).
   - Media flow across sessions can be controlled with `setDirection` or mixed/terminated as required by the application.
   - JSEP implementations do not transmit non-square pixels, though they SHOULD receive and render non-square video with the proper aspect ratio.

## Engineering Takeaways

- Avoid brittle SDP string rewriting ("SDP munging") in WebRTC clients; prefer standard `RTCPeerConnection` transceiver, codec, and simulcast APIs aligned with RFC 9429.
- Ensure WebRTC signaling bridges preserve both `MID` and `"m="` section index on trickled ICE candidates and handle `a=rid` lines cleanly for SFU simulcast routing.

## Primary Sources

- IETF RFC 9429 -- JavaScript Session Establishment Protocol (JSEP) (RFC Editor): https://www.rfc-editor.org/info/rfc9429/
- RFC Editor WebRTC RFC Index: https://www.rfc-editor.org/subjects/webrtc/
