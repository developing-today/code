# Research Supplement: RFC 9626 -- Video Frame Marking RTP Header Extension

- **Batch**: `21513-b660` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B874-B876`)
- **Primary Source**: IETF RFC 9626, *Video Frame Marking RTP Header Extension* (M. Zanaty, E. Berger, S. Nandakumar, Experimental, March 2025) -- https://www.rfc-editor.org/info/rfc9626/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9626 defines an RTP header extension (assigned per RFC 8285) that exposes codec-agnostic video frame and scalability metadata outside the encrypted media payload. This allows RTP switches and Selective Forwarding Units (SFUs) to perform bandwidth-adaptive layer dropping and switching for H.264, HEVC, VP9, and other codecs without needing media decryption keys.

## 2. Core Header Metadata & Usage Rules

1. **Frame & Layer Identification**:
   - Defines a frame as the set of RTP packets sharing an RTP timestamp and SSRC, and a layered frame by `(timestamp, SSRC, TID, LID)` using Temporal-layer ID (`TID`) and spatial/quality Layer ID (`LID`).
   - Recommended for scalable streams; for non-scalable streams, `TID`, `LID`, and `TL0PICIDX` must be zero or omitted.
   - Header extension values must accurately reflect the underlying RTP payload (for example, the discardable `D` bit must be `1` when NAL unit `NRI = 0` or an aggregation/fragmentation unit contains only `NRI = 0` NAL units).
2. **Scalability Structure Constraints**:
   - `TID` and `LID` metadata is recommended for RTP switch forwarding decisions only with fixed, temporally nested hierarchical layering structures where higher temporal layers reference only lower or base temporal layers; it is not recommended for irregular or complex inter-layer dependency graphs.
3. **Interoperation with Layer Refresh Request (LRR, RFC 9627)**:
   - Receivers upgrading to a higher spatial layer use LRR feedback with matching `TID`/`LID` semantics; temporal-layer refreshes via LRR are unnecessary for temporally nested frame-marked streams, and spatial refreshes can be detected via the independent (`I`) bit.

## 3. Relevance to `developing-today/code`

- **End-to-End Encrypted Media Relays**: Exposing minimal, authenticated frame-boundary and discardability metadata outside E2EE payloads enables zero-knowledge media relays and low-latency streaming gateways to shed load gracefully under congestion without decrypting user media.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9626/ (DOI: https://doi.org/10.17487/RFC9626)
- Companion specification referenced: RFC 9627 (https://www.rfc-editor.org/info/rfc9627/)
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.
