# IETF RFC 8035: SDP Offer/Answer Clarifications for RTP/RTCP Multiplexing

- **Batch / Cell**: `21513-b627` / Track C (`C829-C831`)
- **Primary Source**: [RFC 8035 -- Session Description Protocol (SDP) Offer/Answer Clarifications for RTP/RTCP Multiplexing](https://www.rfc-editor.org/info/rfc8035/)
- **Metadata**: Standards Track, published November 2016; Author: C. Holmberg (AVTCORE Working Group); Updates RFC 5761
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Purpose and Scope of the Update

RFC 5761 ("Multiplexing RTP Data and Control Packets on a Single Port") defined the media-level SDP attribute `a=rtcp-mux` to negotiate multiplexing RTP and RTCP packets onto a single IP address and port. However, Section 5.1.1 of RFC 5761 left two Offer/Answer (RFC 3264) edge cases underspecified:

1. Whether an SDP answerer could insert `a=rtcp-mux` into an SDP answer when the corresponding SDP offer did not include `a=rtcp-mux`.
2. Whether negotiating `a=rtcp-mux` applied asymmetrically or symmetrically to both sending and receiving directions.

RFC 8035 updates RFC 5761 Section 5.1.1 to eliminate both ambiguities without changing the wire-level RTP/RTCP demultiplexing rules or RFC 5761 security considerations.

## 2. Normative Offer/Answer Clarifications (Section 3.1)

| Offer/Answer Rule       | Clarification in RFC 8035                                                                                                                                           |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Answerer Gate           | An answerer MUST NOT include `a=rtcp-mux` in an SDP answer unless the associated SDP offer contained `a=rtcp-mux` for that media description.                       |
| Bidirectional Semantics | Successful negotiation of `a=rtcp-mux` applies to both directions -- both endpoints multiplex RTP and RTCP on the negotiated single port for sending and receiving. |
| Fallback Behavior       | If the offerer omits `a=rtcp-mux`, or if the answerer omits `a=rtcp-mux` from the answer, both endpoints fall back to separate RTP and RTCP ports per RFC 5761.     |
| Exclusive Mux Relation  | Later extensions such as RFC 8858 (`a=rtcp-mux-only`) build on RFC 5761 as updated by RFC 8035 when an offerer cannot fall back to separate ports.                  |

## 3. IANA and Security Considerations

- **IANA Registration (Section 5)**: IANA added RFC 8035 as an authoritative reference for the media-level `att-field` registration `rtcp-mux` in the "Session Description Protocol (SDP) Parameters" registry.
- **Security Considerations (Section 4)**: RFC 8035 introduces no new security threats and does not alter the security considerations established in RFC 5761 and RFC 3264.

## 4. Implementation Audit Checklist

- Reject or ignore unsolicited `a=rtcp-mux` attributes in SDP answers when the local offer did not advertise `a=rtcp-mux` on that `m=` line.
- Ensure ICE candidate gathering and media transport binding treat negotiated `a=rtcp-mux` as strictly bidirectional (no half-multiplexed RTP/RTCP sessions).
- Preserve separate RTCP port allocation in the offer until the answer confirms `a=rtcp-mux` (unless `a=rtcp-mux-only` is explicitly negotiated under RFC 8858).

## 5. References

- [RFC 8035 -- Session Description Protocol (SDP) Offer/Answer Clarifications for RTP/RTCP Multiplexing](https://www.rfc-editor.org/info/rfc8035/)
  | Offer/Answer Rule | Clarification in RFC 8035 |
  | --- | --- |
  | Answerer Gate | An answerer MUST NOT include `a=rtcp-mux` in an SDP answer unless the associated SDP offer contained `a=rtcp-mux` for that media description. |
  | Fallback Behavior | If the offerer omits `a=rtcp-mux`, or if the answerer omits `a=rtcp-mux` from the answer, both endpoints fall back to separate RTP and RTCP ports per RFC 5761. |
  | Exclusive Mux Relation | Later extensions such as RFC 8858 (`a=rtcp-mux-only`) build on RFC 5761 as updated by RFC 8035 when an offerer cannot fall back to separate ports. |
