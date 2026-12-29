# Research Supplement: RFC 9600 -- TRILL Explicit Congestion Notification (ECN) Support

- Batch: 21513-b656 (offset-producer-seat)
- Track / Matrix Cells: Track B (B868-B870)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9600 (Proposed Standard), "TRansparent Interconnection of Lots of Links (TRILL): Explicit Congestion Notification (ECN) Support" (D. Eastlake 3rd, B. Briscoe, August 2024) -- https://www.rfc-editor.org/info/rfc9600/

## 1. Executive Summary

RFC 9600 extends Explicit Congestion Notification (ECN) to TRansparent Interconnection of Lots of Links (TRILL) switches (RBridges), specifying how congestion experienced inside a TRILL campus is encoded in the TRILL header extension flags word (RFC 7179) and integrated with end-to-end IP ECN semantics (RFC 6040 and BCP 89 / RFC 9599).

## 2. Protocol Mechanics & Egress Semantics

1. **TRILL Header Extension Flags Word Encoding**:
   - RFC 9600 places congestion notification bits in the critical hop-by-hop / ingress-to-egress TRILL header extension flags word defined in RFC 7179.
   - Transit RBridges signal Congestion Experienced (CCE -- Critical Congestion Experienced) in the TRILL header when queue thresholds are exceeded, improving network efficiency by allowing transport-layer congestion control to react without unnecessary packet drops.
2. **Transport-Agnostic Transit Marking**:
   - A congested transit RBridge marks CCE irrespective of whether the encapsulated inner IP transport indicates ECN capability (ECT(0)/ECT(1) vs Not-ECT).
   - Keeping transit switches decoupled from inner IP header inspection avoids deep packet parsing inside Layer-2 TRILL forwarding hardware.
3. **Egress / Decapsulation Drop Conversion**:
   - At the egress RBridge during decapsulation, the switch reconciles the TRILL CCE indication against the inner IP header ECN field.
   - If the inner transport is ECN-capable, the egress propagates the congestion mark into the inner IP header (CE).
   - If the inner transport is NOT ECN-capable (Not-ECT), the egress MUST convert the CCE indication into a packet drop so non-ECN flows still receive an equivalent congestion signal and cannot starve ECN-capable flows.

## 3. Security & Interoperability Considerations

- RFC 9600 combines TRILL (RFC 6325) and IP ECN (RFC 6040, RFC 9599) without introducing new cryptographic primitives, inheriting both TRILL campus trust boundaries and RFC 9599 ECN encapsulation security considerations.
- Compatible with relaxed ECN experimentation defined in RFC 8311.

## 4. Application to developing-today/code

- Demonstrates a clean split between transit forwarding and edge reconciliation for encapsulated framing layers: transit relays can set a single congestion flag without inspecting inner payloads, provided the edge decapsulator enforces strict drop-on-Not-ECT semantics to prevent unfair bandwidth capture.
