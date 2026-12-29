# IETF RFC 7941: RTP Header Extension for RTCP Source Description (SDES) Items

- **Batch / Cell**: `21513-b627` / Track B (`B829-B831`)
- **Primary Source**: [RFC 7941 -- RTP Header Extension for the RTP Control Protocol (RTCP) Source Description Items](https://www.rfc-editor.org/info/rfc7941/)
- **Metadata**: Standards Track, published August 2016; Authors: M. Westerlund, B. Burman, R. Even, M. Zanaty
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Purpose and Architectural Motivation

Standard RTP sessions (RFC 3550) convey Source Description (SDES) items -- such as `CNAME` or stream identifiers -- inside periodic RTCP compound packets. Because RTCP is transmitted at a lower cadence than RTP media packets and can experience independent packet loss, receivers joining mid-stream or switching sources may receive decodable media before receiving the corresponding RTCP SDES metadata.

RFC 7941 builds on the general RTP header extension mechanism (RFC 5285, later obsoleted by RFC 8285) to carry RTCP SDES items directly inside RTP packet headers. This binds critical source metadata tightly to media packets for timely synchronization without waiting for the next RTCP reporting interval.

## 2. URN Subspace and Registration Rules (Section 5.1)

RFC 7941 establishes a dedicated IETF URN subspace for SDES header extensions:

```text
urn:ietf:params:rtp-hdrext:sdes:<item-name>
```

Each registration under this subspace MUST satisfy three core requirements:

1. **Matching SDES Registry Entry**: A corresponding SDES item type must be registered in the IANA "RTP SDES item types" registry so the header extension carries the exact same semantics as its RTCP counterpart.
2. **Timely Delivery Justification**: The registering specification must justify why the SDES item requires tight media-plane synchronization rather than standard periodic RTCP transport.
3. **Security and Privacy Analysis**: Because RTP header extensions are visible to middleboxes unless explicitly encrypted (e.g., via RFC 6904), registrations must evaluate confidentiality, integrity, and privacy exposure (such as persistent identifiers leaking across sessions).

## 3. Wire Format and Transmission Guidance

- **Encoding**: The RTP header extension payload carries the UTF-8 text string (or binary value) of the SDES item directly, without the RTCP SDES chunk header, item type byte, or length octet, because the RFC 5285 / RFC 8285 header extension ID and length fields already frame the item.
- **Transmission Frequency**: Senders should transmit the SDES header extension when a stream starts, when an SDES value changes, or when packet loss might have prevented reception. When media packets share fate (for example, frames belonging to the same independently decodable video keyframe or audio talkspurt), RFC 7941 recommends sending the extension at most once per independently decodable set of packets to bound overhead.
- **MTU and Fragmentation**: Including SDES items in RTP headers increases per-packet size. Implementations must account for the added header extension bytes during packetization to avoid exceeding the path MTU and triggering IP fragmentation.

## 4. Interoperability and Verification Checklist

| Check Area        | Normative Expectation                                                                                |
| ----------------- | ---------------------------------------------------------------------------------------------------- |
| SDP Negotiation   | Extension URI negotiated via `a=extmap:<id> urn:ietf:params:rtp-hdrext:sdes:<item>`                  |
| Header Framing    | Supports both one-byte (<= 16 bytes) and two-byte (<= 255 bytes) RFC 5285 / RFC 8285 forms as needed |
| RTCP Parity       | RTCP SDES reporting remains active as the authoritative fallback and steady-state mechanism          |
| Header Encryption | Apply RFC 6904 SRTP header extension encryption when SDES values are privacy-sensitive               |

## 5. References

- [RFC 7941 -- RTP Header Extension for the RTP Control Protocol (RTCP) Source Description Items](https://www.rfc-editor.org/info/rfc7941/)
