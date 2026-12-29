# Research Supplement: RFC 9607 -- RTP Payload Format for the SCIP Codec

- Batch: 21513-b657 (code-producer-seat)
- Track / Matrix Cells: Track E (E868-E870)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9607 (Proposed Standard), "RTP Payload Format for the Secure Communication Interoperability Protocol (SCIP) Codec" (D. Hanson, M. Faller, K. Maver, July 2024) -- https://www.rfc-editor.org/info/rfc9607/

## 1. Executive Summary

RFC 9607 registers the `audio/scip` and `video/scip` RTP media subtypes (per RFC 4855 and RFC 6838) so that the Secure Communication Interoperability Protocol (SCIP) can establish secure voice, data, and video sessions over a basic RTP transport channel without requiring middlebox payload inspection or SRTP.

## 2. Protocol Architecture & Anti-Ossification Guarantees

1. **Opaque End-to-End Tunneling over Basic RTP**:
   - SCIP treats RTP as a transparent, Clearmode-like transport channel (comparable to RFC 4040), allowing SCIP to remain network-agnostic across IP networks and non-IP digital links (PSTN, ISDN).
   - `audio/scip` SHALL use an 8000 Hz RTP clock rate.
   - Because SCIP encrypts and integrity-protects its own payloads and implements application-layer reliability, neither SRTP payload protection nor RTCP retransmission negotiation is required.
2. **MTU-Bounded Packetization & Integrity Sensitivity**:
   - SCIP handles packetization and depacketization internally, producing encrypted media packets bounded by the path MTU.
   - Any in-flight modification of the SCIP RTP payload triggers an integrity violation at the SCIP endpoints, causing communication failure.
3. **Middlebox Non-Inspection (Anti-Ossification)**:
   - SCIP negotiates protocol versions and cryptographic suites internally; per RFC 9170 principles, middleboxes MUST treat the SCIP RTP payload as opaque and refrain from parsing it, preventing protocol ossification.

## 3. Application to developing-today/code

- Reinforces an end-to-end encrypted media/message transport boundary for `developing-today/code` relays: keep inner encrypted payloads completely opaque to relays and SFUs, bound frames to path MTU at the sender, and avoid layering redundant transport retransmission or middlebox deep-packet inspection.
