# Research Supplement: IETF RFC 8841 -- SDP Offer/Answer for SCTP over DTLS

- **Batch**: `21513-b577` (`code-producer-seat`)
- **Track / Items**: Track C (`C766-C768`)
- **Primary Sources**:
  - IETF RFC 8841 Info Page -- https://www.rfc-editor.org/info/rfc8841/
  - IETF MMUSIC Draft Lineage (`draft-ietf-mmusic-sctp-sdp`) -- https://datatracker.ietf.org/doc/html/draft-ietf-mmusic-sctp-sdp-23
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. SDP Protocol Identifiers (`UDP/DTLS/SCTP` and `TCP/DTLS/SCTP`)

Published in January 2021 (C. Holmberg et al., IETF MMUSIC Working Group), RFC 8841 defines two SDP `m=` line `<proto>` values for negotiating Stream Control Transmission Protocol (SCTP) associations transported over DTLS (RFC 8261):

- **`UDP/DTLS/SCTP`**
- **`TCP/DTLS/SCTP`**

Like `UDP` and `TCP`, these proto values describe only the transport stack; the upper-layer protocol (for example, `webrtc-datachannel` per RFC 8832) is carried in the `<fmt>` field of the `m=` line:

```text
m=application 12345 UDP/DTLS/SCTP webrtc-datachannel
a=sctp-port:5000
a=max-message-size:100000
```

## 2. `sctp-port` and `max-message-size` Media Attributes

- **`a=sctp-port:<port>`**: Mandatory media-level attribute associated with the `m=` line (`0..65535`, `1*5DIGIT`, no leading zeroes) identifying the SCTP port on top of the DTLS association. For `TCP/DTLS/SCTP`, an offer MUST also associate an SDP `connection` attribute with value `new`.
- **`a=max-message-size:<bytes>`**: Optional media-level attribute (`1*DIGIT`, no leading zeroes) declaring the maximum SCTP user message size in bytes the endpoint is willing to receive:
  - **Asymmetric per direction**: Offer and answer values are independent; an SCTP endpoint MUST NOT send a user message larger than the peer's advertised maximum.
  - **Default**: If omitted, the default maximum message size is **64K**.
  - **Zero sentinel**: A value of `0` indicates the endpoint will handle messages of any size, subject to local memory capacity.
  - **Mux category**: `CAUTION` (multiple SCTP associations over a single DTLS association are outside the scope of RFC 8841, so no mux rules are defined for `UDP/DTLS/SCTP` or `TCP/DTLS/SCTP`).

## 3. Signaling & Transport Specification Takeaways

1. **Directional Size Enforcement**: Data-channel senders must track the peer's advertised `max-message-size` separately from their own receive limit, defaulting to 64K when absent and treating `0` as unbounded.
2. **Strict ABNF Hygiene**: Parsers and generators must reject leading zeroes in both `sctp-port` and `max-message-size` values and require `a=sctp-port` whenever `UDP/DTLS/SCTP` or `TCP/DTLS/SCTP` is negotiated.
3. **Single-Association Scoping**: Because mux rules are undefined (`CAUTION`), session-layer specs should bind at most one SCTP association per negotiated DTLS transport tuple.
