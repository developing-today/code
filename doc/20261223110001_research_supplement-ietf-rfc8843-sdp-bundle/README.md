# IETF RFC 8843: Negotiating Media Multiplexing Using SDP (`BUNDLE`)

- **Track**: Track C (`C769-C771`)
- **Batch**: `21513-b580` (`offset-producer-seat`)
- **Primary Source**: C. Holmberg, H. Alvestrand, and C. Jennings, _Negotiating Media Multiplexing Using the Session Description Protocol (SDP)_, IETF Proposed Standard RFC 8843, January 2021, DOI `10.17487/RFC8843` (`https://www.rfc-editor.org/info/rfc8843/`). Updates RFC 3264, RFC 5888, and RFC 7941.
- **Related Specification**: RFC 8860 (Sending Multiple Types of Media in a Single RTP Session, `https://www.rfc-editor.org/info/rfc8860/`).

## 1. Architecture and Grouping Semantics

RFC 8843 defines the `BUNDLE` grouping semantic (`a=group:BUNDLE <mid1> <mid2> ...`) under the SDP Grouping Framework (RFC 5888) so multiple SDP media descriptions (`m=` sections) can share a single 5-tuple transport (address and port) for both RTP and non-RTP media (such as SCTP/DTLS data channels).

Core protocol elements:

1. **MID Identification**: Every `m=` section included in a BUNDLE group carries a unique `a=mid:<id>` tag (at most one MID per `m=` section).
2. **RTP/RTCP Demultiplexing**: RFC 8843 defines a new RTCP Source Description (SDES) item and a corresponding RTP header extension carrying the `MID` value. Receivers maintain a MID-to-`m=`-section routing table to demultiplex incoming RTP streams arriving on the shared BUNDLE transport.
3. **Shared Transport Parameters**: Transport-level attributes (ICE candidates, DTLS `fingerprint`, `setup`, `tls-id`) are negotiated once for the shared transport via the designated tagged `m=` section.

## 2. Offer/Answer State Machine Rules

### Initial and Subsequent Offers

- In an initial offer, an offerer may assign unique addresses/ports to each bundled `m=` section (allowing fallback if the answerer does not support BUNDLE) or mark non-tagged `m=` sections with `a=bundle-only` and port `0` to require multiplexing.
- In **subsequent offers** after BUNDLE is established, the offerer selects an **offerer-tagged `m=` section**, assigns the shared BUNDLE address and port to it, and marks all other bundled `m=` sections with `a=bundle-only` and port `0`.

### Answers

When generating an answer containing an accepted BUNDLE group, the answerer MUST:

1. Select the offerer-tagged `m=` section (which MUST NOT be changed in subsequent answers while it remains in the BUNDLE group).
2. Select the **answerer-tagged `m=` section** and assign the answerer's shared BUNDLE address and port to it.
3. Assign port `0` together with `a=bundle-only` to every other `m=` section in that BUNDLE group.

### Group Transitions

- An answerer MUST NOT move an `m=` section directly from one BUNDLE group to a different BUNDLE group within an answer. To relocate an `m=` section across BUNDLE groups, it must first be removed from the original group and then added to the target group in a subsequent offer.

## 3. Spec-Gen Invariants and Validation Checklist

- **Unique MIDs**: Reject any SDP containing duplicate `a=mid` values or bundled `m=` sections lacking an `a=mid` attribute.
- **Port-Zero Disambiguation**: Distinguish rejected `m=` sections (port `0` without `a=bundle-only` or omitted from `a=group:BUNDLE`) from active bundled `m=` sections (port `0` with `a=bundle-only` and listed in `a=group:BUNDLE`).
- **Tagged Section Stability**: Verify that the offerer-tagged `m=` section carries all `IDENTICAL` and `TRANSPORT` mux-category attributes and does not drift across answers.
