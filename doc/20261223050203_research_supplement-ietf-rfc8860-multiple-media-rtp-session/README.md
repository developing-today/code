# IETF RFC 8860: Sending Multiple Types of Media in a Single RTP Session

- **Batch**: `21513-b584` (`Track C`, cells `C775-C777`)
- **Primary References**:
  - IETF RFC 8860 (Proposed Standard, January 2021, M. Westerlund, C. Perkins, J. Lennox; updates RFC 3550 and RFC 3551): `https://www.rfc-editor.org/info/rfc8860/`
  - IETF Datatracker (`draft-ietf-avtcore-multi-media-rtp-session-13`): `https://datatracker.ietf.org/doc/draft-ietf-avtcore-multi-media-rtp-session/13/`

## Scope and Historical Update to RFC 3550 / RFC 3551

RFC 3550 (RTP) and RFC 3551 (RTP/AVP) historically discouraged or prohibited carrying distinct media types (such as audio and video) within a single RTP session, assuming one transport flow per media type. RFC 8860 formally updates both RFC 3550 and RFC 3551 to permit sending multiple media types in a single RTP session when defined applicability and signaling conditions are satisfied.

RFC 8860 sits alongside two companion RTP multiplexing specifications:

- **RFC 8108**: Addresses sending multiple RTP streams of the _same_ media type in a single RTP session.
- **RFC 7160**: Defines rules for supporting multiple RTP timestamp clock rates within a single RTP session.
- **RFC 8860**: Extends single-session RTP to heterogeneous media types (e.g., audio + video + text), forming the RTP-layer foundation for SDP BUNDLE (`RFC 8843`).

## Key Technical Constraints and Risk Areas

Mixing heterogeneous media types on one RTP session introduces specific protocol constraints that endpoints and middleboxes must enforce:

1. **Payload Type (PT) Space Exhaustion**: RTP provides a 7-bit Payload Type field (values `0..127`, with dynamic allocations typically constrained further by static assignments and RTCP demultiplexing ranges). Combining multiple media types -- each with primary codecs plus redundant or retransmission payload types (e.g., RTX, RED, FEC, CN, DTMF) -- increases the risk of exhausting available payload types in a single session.
2. **Media-Specific RTP and RTCP Extensions**: Certain RTP header extensions and RTCP feedback/report messages are defined only for a specific media type (for example, video-only feedback or audio-level extensions). RFC 8860 flags extensions whose semantics do not cleanly partition across mixed media types as incompatible unless scoped per-SSRC or explicitly safe in mixed sessions.
3. **Mandatory Explicit Signaling**: All participants in the RTP session MUST be explicitly informed through signaling (such as SDP BUNDLE negotiation) that the session carries multiple media types. Legacy endpoints expecting single-media RTP sessions can misinterpret SSRCs, payload types, or RTCP bandwidth calculations if mixed media arrives unannounced.
4. **Divergent Security Requirements**: Because SRTP/DTLS-SRTP security contexts and cryptographic policies are commonly bound to the RTP session or transport, media types with incompatible security or confidentiality requirements may still require separate RTP sessions rather than sharing one multiplexed flow.

## Operational Summary for Transport and Media Stacks

| Dimension               | Single-Media Legacy Assumption (`RFC 3550`) | Multi-Media RTP Session (`RFC 8860`)                        |
| ----------------------- | ------------------------------------------- | ----------------------------------------------------------- |
| Media types per session | One (e.g., audio-only or video-only)        | Multiple heterogeneous types (e.g., audio + video)          |
| Clock rates             | Typically uniform per session               | Mixed clock rates governed by `RFC 7160`                    |
| Payload Type budget     | Scoped to one media type                    | Shared across all media types and redundancy formats        |
| Signaling               | Implicit per `m=` transport                 | Explicit multi-media session signaling required             |
| Security boundary       | Per-media transport isolation               | Shared session security; split sessions if policies diverge |

Implementations adopting RFC 8860 must budget dynamic payload types conservatively across all bundled media lines, validate RTCP reporting intervals across differing media bitrates, and keep separate RTP sessions whenever QoS/DSCP marking or security policies cannot be unified.
