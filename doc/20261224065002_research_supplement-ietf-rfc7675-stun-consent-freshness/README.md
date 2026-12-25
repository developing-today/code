# IETF RFC 7675: STUN Usage for Consent Freshness

- **Primary Source**: [IETF RFC 7675](https://www.rfc-editor.org/info/rfc7675/) -- _Session Traversal Utilities for NAT (STUN) Usage for Consent Freshness_, M. Perumal, D. Wing, R. Ravindranath, T. Reddy, M. Thomson (October 2015, Proposed Standard)
- **Batch / Track**: `21513-b620` / Track B (`B820-B822`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Security Motivation

In WebRTC deployments, untrusted web applications running inside a browser can initiate peer-to-peer UDP or TCP flows. Without ongoing proof that the remote peer still wishes to receive traffic, a malicious script could abuse a browser to flood an unwilling victim after a brief initial handshake or IP reassignment. RFC 7675 defines an application-level **consent freshness** mechanism using STUN that operates per **5-tuple** without modifying core ICE procedures (RFC 5245).

## 2. Consent Lifecycle

1. **Initial Consent (Full ICE Only)**:
   - Consent to send non-ICE traffic to a remote transport address (IP address plus UDP or TCP port) is initially obtained only by full ICE implementations when a candidate pair enters the ICE `Succeeded` state.
   - Consent is strictly an application-level protocol signal; no human intervention is involved.
2. **Periodic Renewal and 30-Second Expiry**:
   - RFC 7675 establishes a **30-second expiry time** on consent.
   - To maintain consent, the sending endpoint periodically issues authenticated STUN Binding requests over the active 5-tuple; receiving a valid response refreshes the 30-second consent timer.
3. **Expiration and Immediate Revocation**:
   - If consent expires without a timely valid STUN response, or if consent is explicitly revoked (for example, via a fatal ICMP/TCP error or DTLS close alert per Section 5.2), the endpoint must cease sending non-ICE traffic on that 5-tuple.
4. **Transport and Security Interactions**:
   - DTLS applicability follows RFC 7350 Section 4.2, and RFC 7675 notes that DiffServ Codepoints (DSCP) on consent probes should not inadvertently cause consent checks to traverse a different queue behavior than the media path.

## 3. Specification and Design Takeaways

- **Defense Against Browser-Launched Floods**: Bounding unacknowledged media transmission to 30 seconds limits the blast radius of zombie or redirected WebRTC flows.
- **Per-5-Tuple Granularity**: Because consent is scoped to a single 5-tuple, path migrations or ICE restarts must re-establish consent on the new candidate pair before sending media.
- **Primary Source**: [IETF RFC 7675](https://www.rfc-editor.org/info/rfc7675/) -- *Session Traversal Utilities for NAT (STUN) Usage for Consent Freshness*, M. Perumal, D. Wing, R. Ravindranath, T. Reddy, M. Thomson (October 2015, Proposed Standard)
