# IETF RFC 8864: Negotiation Data Channels Using the Session Description Protocol (SDP)

- **Batch**: `21513-b587` (`Track C`, cells `C778-C780`)
- **Primary Reference**:
  - IETF RFC 8864 (Standards Track, January 2021, K. Drage, M. Makaraju, R. Ejzak, J. Marcon, R. Even Ed.): `https://www.rfc-editor.org/info/rfc8864/`

## Scope and Out-of-Band Non-DCEP Setup

WebRTC data channels (`RFC 8831`) can be established either in-band via the Data Channel Establishment Protocol (DCEP) or out-of-band via an external signaling protocol. RFC 8864 specifies how to negotiate WebRTC data channels out-of-band using the SDP offer/answer model (`RFC 3264`) over the single SCTP-over-DTLS association negotiated per `RFC 8841`.

## SDP Attributes Defined by RFC 8864

RFC 8864 introduces two media-level SDP attributes for external data channel negotiation:

| SDP Attribute | Role                               | Key Semantics                                                                                                                                                 |
| ------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `a=dcmap:`    | Data channel mapping               | Declares a data channel's SCTP stream identifier, optional subprotocol identifier, label, reliability parameters (`max-retr`, `max-time`), and ordering mode. |
| `a=dcsa:`     | Data channel subprotocol attribute | Carries subprotocol-specific SDP attributes scoped to a particular data channel identified by its stream ID (Section 5.2).                                    |

## Offer/Answer Atomicity and Error Handling Rules

1. **Mutually Exclusive Reliability Parameters**: If an SDP offer contains conflicting parameters (such as both `max-retr` and `max-time`), the receiver MUST reject the SDP offer; if an SDP answer contains both, the offerer MUST treat the offer/answer exchange as failed.
2. **Atomic Offer/Answer Semantics**: Consistent with `RFC 3264`, the offer/answer exchange is atomic -- if an answer is rejected, the session reverts to the state prior to the offer.
3. **Channel Opening Trigger**: When an agent sends an SDP offer to open a new data channel over an already-established SCTP association, the channel becomes open either upon receiving the confirming SDP answer or upon receiving data on that channel from the peer, whichever occurs first.
4. **Orphaned or Unknown `a=dcsa:` Handling**:
   - If an SDP offer or answer contains `a=dcsa:` lines without any `a=dcmap:` attributes, this is an error case and the receiver MUST discard the `a=dcsa:` attributes.
   - If an `a=dcsa:` line carries an unknown subprotocol attribute, or a known attribute whose semantics are undefined for data channel transport, the receiver SHOULD ignore the entire `a=dcsa:` line rather than failing the session.

## Operational Context

RFC 8864 links WebRTC data channel subprotocol identifiers to the IANA registry (Section 9.1) without assigning new values, enabling SIP/WebRTC gateways and applications that require pre-negotiated SCTP streams (such as MSRP or BFCP over WebRTC data channels) to open channels deterministically before media or DCEP traffic begins.
