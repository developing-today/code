# Track F (F907-F909): Closing the RTP Payload Format Media Types Registry (RFC 9751)

- Batch: `21513-b686` (`primary-producer-seat`)
- Continuation Target: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- Primary Source: [RFC 9751: Closing the RTP Payload Format Media Types Registry](https://www.rfc-editor.org/info/rfc9751/) (M. Westerlund, IETF AVTCORE WG, March 2025, Proposed Standard; updates RFC 8088)

## 1. F907: Registry Closure and Canonical Media Types Consolidation

RFC 9751 eliminates dual-registry drift for Real-time Transport Protocol (RTP) payload formats:

- **Closure of Redundant Sub-Registry**: Permanently closes the IANA **RTP Payload Format Media Types** registry under `iana.org/assignments/rtp-parameters` to all future registrations.
- **Update to RFC 8088 Section 7.4**: New RTP payload format specifications MUST register their media types exclusively in the canonical IANA **Media Types** registry (`iana.org/assignments/media-types/`) and MUST NOT request additions to the closed `rtp-parameters` sub-registry.
- **Erroneous Note Removal**: Corrects the historic IANA registry note that erroneously cited RFC 4855 (which contained no maintenance instructions for the `RTP Payload Format Media Types` sub-registry).

## 2. F908: Historical Backfill (17 Entries) and Reference Updates (2 Entries)

Before freezing the sub-registry as a historical snapshot, RFC 9751 directs IANA to reconcile 19 omissions and stale references:

- **Table 1 Backfill (17 Missing Entries)**:
  - `application/flexfec`
  - `audio/EVRCNW`, `audio/EVRCNW0`, `audio/EVRCNW1`
  - `audio/aptx`, `audio/opus` (48 kHz), `audio/G711-0`, `audio/flexfec`
  - `text/flexfec`, `text/ttml+xml`
  - `video/VP8`, `video/AV1`, `video/HEVC`, `video/smpte291`, `video/VVC`, `video/EVC`, `video/flexfec`
- **Table 2 Updates (2 Existing Entries)**:
  - `audio/MP4A-LATM` (updated reference to RFC 6416)
  - `video/MP4V-ES` (updated reference to RFC 6416)

## 3. F909: Tooling, SDP Negotiation, and Spec-Author Guidance

- **Single Source of Truth**: Automated media-type linters, SDP `a=rtpmap` validators, and WebRTC/RTP capability tables MUST resolve RTP payload format media types from `iana.org/assignments/media-types/` rather than scraping the frozen `rtp-parameters` table.
- **IANA Considerations Boilerplate**: Future RTP payload format drafts MUST omit requests to update `RTP Payload Format Media Types` and follow RFC 6838 / RFC 8088 (as updated by RFC 9751) registration templates targeting `media-types`.

## 4. Conformance Checklist

1. Point all RTP media-type registry lookups and code generators exclusively to `iana.org/assignments/media-types/`.
2. Treat `iana.org/assignments/rtp-parameters` ("RTP Payload Format Media Types") as read-only historical reference including the 17 Table 1 backfills and 2 Table 2 RFC 6416 updates.
3. Ensure new RTP payload specifications do not include IANA registration requests against the closed sub-registry.
