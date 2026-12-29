# IETF RFC 9143: Negotiating Media Multiplexing Using SDP (BUNDLE)

- **Primary Source**: [IETF RFC 9143](https://www.rfc-editor.org/info/rfc9143/) -- _Negotiating Media Multiplexing Using the Session Description Protocol (SDP)_, C. Holmberg, H. Alvestrand, C. Jennings (February 2022, Proposed Standard; updates RFC 3264, RFC 5888, RFC 7941; obsoletes RFC 8843)
- **Batch / Track**: `21513-b618` / Track B (`B817-B819`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Motivation

RFC 9143 specifies the `BUNDLE` grouping semantic within the Session Description Protocol (SDP) Grouping Framework (RFC 5888). Instead of allocating a separate transport flow, ICE candidate pair, and RTP session for each SDP media description (`"m="` section), endpoints use `BUNDLE` to negotiate multiplexing multiple `"m="` sections onto a single 5-tuple (the **BUNDLE transport** identified by a shared **BUNDLE address:port**). This reduces NAT traversal overhead, simplifies firewall traversal, and aligns with WebRTC media transport requirements while remaining backward-compatible with endpoints that do not support `BUNDLE`.

## 2. Core Protocol Mechanisms

1. **SDP Grouping Attribute (`a=group:BUNDLE`)**:
   - Lists the media identification (`mid`) tags of `"m="` sections proposed or accepted for multiplexing onto a single 5-tuple.
   - A given `BUNDLE address:port` MUST be associated with only one `BUNDLE` group at a time; reusing the same transport address across distinct `BUNDLE` groups violates the multiplexing boundary.
2. **Offer/Answer Transport Negotiation (RFC 3264 Updates)**:
   - In an initial offer, an offerer may assign unique addresses or a shared address to bundled `"m="` sections depending on backward-compatibility needs, and selects a **BUNDLE-tag** (the first `mid` in the `a=group:BUNDLE` line) to identify the transport parameters.
   - Once negotiated, all bundled `"m="` sections share a single set of Interactive Connectivity Establishment (ICE, RFC 8445) candidates and a single RTP session (RFC 3550) using symmetric RTP (RFC 4961).
   - An answerer MUST NOT move an `"m="` section directly from one `BUNDLE` group into another within an answer; to relocate an `"m="` section, the endpoint must first move it out of the original `BUNDLE` group and then initiate a subsequent offer to add it to the target group.
3. **`a=bundle-only` Attribute**:
   - Marks an `"m="` section that should only be accepted if it is multiplexed inside the negotiated `BUNDLE` group (typically paired with a zero port in the initial offer so non-BUNDLE answerers reject that `"m="` section cleanly).
   - If `a=bundle-only` appears on a non-bundled `"m="` section, the attribute MUST be discarded.
4. **Media Stream Demultiplexing (`MID` SDES Item and RTP Header Extension)**:
   - Because multiple `"m="` sections share one RTP session and transport 5-tuple, RFC 9143 defines a new RTCP Source Description (SDES) item (`MID`) and a corresponding RTP header extension so receivers can associate incoming RTP streams (SSRCs) with the exact `"m="` section `mid` value.

## 3. Specification and Design Takeaways

- **Single 5-Tuple Invariant**: Transport-level state (ICE checks, DTLS handshake, congestion control, and NAT bindings) is amortized once per `BUNDLE` group rather than once per `"m="` section.
- **Explicit State Transitions**: Prohibiting direct cross-group `"m="` transfers inside an SDP answer prevents ambiguous transport rebinding during offer/answer glare or partial rollbacks.
- **Graceful Degradation**: Non-BUNDLE peers ignore the unknown `BUNDLE` group semantic and either fall back to per-`"m="` transports or reject `bundle-only` sections with port `0`.
