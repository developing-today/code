# Track H Living Spec: BGP SR Policy Segment Type Extensions (RFC 9831)

- Batch: `21513-b705`
- Cells: `H931`, `H932`, `H933`
- Primary Source: RFC 9831, _Segment Type Extensions for BGP Segment Routing (SR) Policy_ (Experimental, September 2025, IETF IDR WG; K. Talaulikar, Ed., C. Filsfils, S. Previdi, P. Mattes, D. Jain; https://www.rfc-editor.org/info/rfc9831/)
- Related Standards: RFC 9830 (BGP SR Policy SAFI 73), RFC 9256 (SR Policy Architecture), RFC 8402, RFC 8660, RFC 8754, RFC 8986, RFC 9552

## Scope & Core Contract

RFC 9831 extends the BGP SR Policy SAFI (SAFI 73, introduced in RFC 9830 with Segment Types A and B) to signal the remaining SR Segment Types C through K defined in RFC 9256 Section 4 for both SR-MPLS and SRv6 data planes. Validation of explicit paths encoded in a Segment List sub-TLV remains outside BGP and is performed by the Segment Routing Policy Module (SRPM); mixing SR-MPLS and SRv6 segments makes a segment list invalid per RFC 9256 Section 5.1.

## IANA Segment List Sub-TLV Code Points & Lengths

Under the BGP Tunnel Encapsulation `SR Policy Segment List Sub-TLVs` registry:

1. **Type C (Sub-TLV Type 3)** -- IPv4 Node Address (4B) + optional SR Algorithm + optional SR-MPLS SID (4B). Value length MUST be `10` with SID, else `6`.
2. **Type D (Sub-TLV Type 4)** -- IPv6 Node Address (16B) + optional SR Algorithm + optional SR-MPLS SID (4B). Value length MUST be `22` with SID, else `18`.
3. **Type E (Sub-TLV Type 5)** -- Local Interface ID (4B, RFC 9552 TLV 258) + IPv4 Node Address (4B) + optional SR-MPLS SID (4B). Value length MUST be `14` with SID, else `10`.
4. **Type F (Sub-TLV Type 6)** -- Local IPv4 Address (4B) + Remote IPv4 Address (4B) + optional SR-MPLS SID (4B). Value length MUST be `14` with SID, else `10`.
5. **Type G (Sub-TLV Type 7)** -- Local Interface ID (4B) + IPv6 Local Node Address (16B) + Remote Interface ID (4B, MAY be 0) + IPv6 Remote Node Address (16B, MAY be 0) + optional SR-MPLS SID (4B). Value length MUST be `46` with SID, else `42`.
6. **Type H (Sub-TLV Type 8)** -- Local IPv6 Address (16B) + Remote IPv6 Address (16B) + optional SR-MPLS SID (4B). Value length MUST be `38` with SID, else `34`.
7. **Type I (Sub-TLV Type 14; early draft TLV 10 deprecated)** -- IPv6 Node Address (16B) + optional SR Algorithm + optional SRv6 SID (16B, MAY be 0 when signaling behavior/structure only) + optional SRv6 Endpoint Behavior and SID Structure (8B, MUST NOT be included without SRv6 SID). Value length MUST be `42` (both), `34` (SID only), or `18` (no SID).
8. **Type J (Sub-TLV Type 15; early draft TLV 11 deprecated)** -- Local/Remote Interface IDs (4B each) + IPv6 Local/Remote Node Addresses (16B each) + optional SR Algorithm + optional SRv6 SID (16B) + optional 8B Endpoint Behavior and SID Structure. Value length MUST be `66` (both), `58` (SID only), or `42` (no SID).
9. **Type K (Sub-TLV Type 16; early draft TLV 12 deprecated)** -- Local/Remote IPv6 Addresses (16B each) + optional SR Algorithm + optional SRv6 SID (16B) + optional 8B Endpoint Behavior and SID Structure. Value length MUST be `58` (both), `50` (SID only), or `34` (no SID).

## SR Policy Segment Flags Matrix

RFC 9831 allocates Bit 1 (**A-Flag**, SR Algorithm Flag) and Bit 2 (**S-Flag**, SID Specified Flag) in the `SR Policy Segment Flags` registry alongside existing **V-Flag** (Bit 0) and **B-Flag** (Bit 3):

- **V-Flag**: applies to all Segment Types (A-K).
- **A-Flag**: applies to Types C, D, I, J, K; MUST be ignored for Types A, B, E, F, G, H. When A-Flag is unset, the SR Algorithm octet MUST be zero on transmission and ignored on receipt.
- **S-Flag**: applies to Types C, D, E, F, G, H, I, J, K; MUST be ignored for Types A and B.
- **B-Flag**: applies to Types B, I, J, K; MUST be ignored for Types A, C, D, E, F, G, H.
- Reserved octets in Types E, F, G, H MUST be set to zero on transmission and ignored on receipt.

## Conformance & Verification Targets

- Exact length validation per Segment Type (rejecting mismatched lengths and rejecting SRv6 Endpoint Behavior/SID Structure without an accompanying SRv6 SID).
- Strict flag applicability matrix enforcement across Types A-K and deprecation check ensuring legacy draft TLVs 10, 11, and 12 are not emitted for Types I, J, and K.
- Security and manageability inherit RFC 9830 directly without new threat vectors.
