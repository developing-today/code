# IETF RFC 8858: Indicating Exclusive Support of RTP and RTCP Multiplexing Using SDP (`rtcp-mux-only`)

- **Track**: Track C (`C772-C774`)
- **Batch**: `21513-b582` (`offset-producer-seat`)
- **Primary Source**: C. Holmberg, _Indicating Exclusive Support of RTP and RTP Control Protocol (RTCP) Multiplexing Using the Session Description Protocol (SDP)_, IETF Proposed Standard RFC 8858, January 2021, DOI `10.17487/RFC8858` (`https://www.rfc-editor.org/info/rfc8858/`). Updates RFC 5761.

## 1. Motivation and Attribute Definition

RFC 5761 introduced `a=rtcp-mux` to negotiate RTP and RTCP multiplexing on a single IP address and port, with fallback to separate ports if the remote peer did not support multiplexing. Modern endpoints (such as W3C WebRTC peers) often choose not to implement separate-port RTCP fallback at all. RFC 8858 defines a dedicated SDP attribute to signal **exclusive** RTP/RTCP multiplexing support:

- **Name**: `rtcp-mux-only` (property attribute, no value; syntax `a=rtcp-mux-only`)
- **Usage Level**: Media-level (`m=` section), charset-independent.
- **Mux Category**: `IDENTICAL` (for SDP BUNDLE / RFC 8859).
- **Scope Restriction**: Applies to the entire associated media description and **MUST NOT** be defined per SSRC (`a=ssrc`, RFC 5576).

## 2. Updates to RFC 5761 and ICE Candidate Rules

RFC 8858 updates RFC 5761 (Sections 5.1.1 and 5.1.3) and clarifies ICE (RFC 8445) signaling when an offerer cannot send or receive RTCP on a separate port:

- **No RTCP Fallback Port or Candidates**: When an offerer indicates exclusive RTP/RTCP multiplexing support, it **MUST NOT** include `a=candidate:` lines for RTCP (component ID 2) and **MUST NOT** provide a fallback RTCP port via `a=rtcp:`.
- **Disambiguating ICE-Only RTP Candidates**: Providing only RTP candidates (component ID 1) does not by itself imply exclusive RTP/RTCP multiplexing (for example, RTCP candidates are also omitted if RTCP is unsupported). `a=rtcp-mux-only` removes this ambiguity explicitly.
- **Interoperability Trade-off**: If a peer requires separate RTP/RTCP ports (such as a radio bearer split or a legacy non-muxing gateway), fallback cannot be enabled and the media description must be rejected if the peer cannot accept multiplexing.

## 3. Spec-Gen Invariants and Validation Checklist

- Reject any SDP `m=` section that combines `a=rtcp-mux-only` with `a=rtcp:` fallback ports or RTCP ICE candidates (component ID 2).
- Reject per-SSRC `a=ssrc:<id> rtcp-mux-only` declarations.
- Enforce `IDENTICAL` mux-category semantics when `a=rtcp-mux-only` appears in a BUNDLE group (RFC 8843).
