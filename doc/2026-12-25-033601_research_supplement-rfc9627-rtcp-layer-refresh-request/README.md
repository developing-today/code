# Research Supplement: RFC 9627 -- The Layer Refresh Request (LRR) RTCP Feedback Message

- **Batch**: `21513-b661` (`code-producer-seat`)
- **Track / Cells**: Track C (`C874-C876`)
- **Primary Source**: IETF RFC 9627, *The Layer Refresh Request (LRR) RTCP Feedback Message* (J. Lennox, D. Hong, J. Uberti, S. Holmer, M. Flodman, Standards Track, March 2025) -- https://www.rfc-editor.org/info/rfc9627/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9627 defines the Layer Refresh Request (LRR) RTCP Payload-Specific Feedback Message (`FMT = 10` in the IANA FMT Values for PSFB Payload Types registry). Unlike a Full Intra Request (FIR, RFC 5104) that refreshes an entire video stream, LRR allows a receiver or RTP switch to request a state refresh of only specific spatial/quality (`LID`) or temporal (`TID`) substreams in a scalable media stream, minimizing keyframe bitrate spikes.

## 2. Core Protocol Mechanics

1. **Selective Substream Refresh**:
   - Carries one or more Feedback Control Information (FCI) entries (total feedback message length `2 + 3 * N` 32-bit words for `N` FCI entries), each naming the target temporal-layer ID (`TID`) and spatial/quality layer ID (`LID`).
   - When used alongside the Video Frame Marking RTP Header Extension (RFC 9626) or scalable payload formats like VP9 (RFC 9628), `TID` and `LID` syntax must match identically.
2. **Sender & Receiver Usage Rules**:
   - LRR should be sent only on explicit decoder state transitions -- such as when a receiver begins decoding a higher spatial/quality layer that it previously discarded.
   - For multi-layer requests (e.g., MRMT), the sender refreshes all requested layers simultaneously in decode order on the RTP session carrying the stream.

## 3. Relevance to `developing-today/code`

- **Bandwidth-Efficient Stream Upgrades**: Pairing selective layer refreshes (RFC 9627) with frame-marking headers (RFC 9626) avoids full-stream keyframe storms when viewers join or upgrade quality tiers in multi-party streaming gateways.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9627/ (DOI: https://doi.org/10.17487/RFC9627)
- Companion specifications: RFC 9626 (https://www.rfc-editor.org/info/rfc9626/), RFC 9628 (https://www.rfc-editor.org/info/rfc9628/)
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.
