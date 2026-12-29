# RFC 10093: BGP Next Hop-Dependent Characteristics Attribute

- **Document:** RFC 10093 (Proposed Standard, December 2026)
- **Authors:** B. Decraene (Ed.), K. Kompella, S. Krier, S. Mohanty, J. Scudder (Ed.), K. Wang, B. Wen
- **Working Group / Area:** Inter-Domain Routing (IDR) / Routing Area (RTG)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10093/
- **DOI:** https://doi.org/10.17487/RFC10093
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10093 defines the **BGP Next Hop-Dependent Characteristics Attribute (`NHC`)**, an optional transitive BGP path attribute (Type Code **`39`**) that conveys forwarding-plane path characteristics tied to a route's BGP next hop across multiple hops (including through NHC-unaware route reflectors). Unlike session-scoped BGP Capabilities (RFC 5492), an NHC applies exclusively to the NLRI advertised in the specific BGP UPDATE carrying it.

To detect NHC-unaware intermediate speakers that rewrite the BGP next hop without regenerating the NHC, the attribute embeds the originator's (or last updater's) next-hop address in its header. Receivers compare the embedded address against the route's BGP next hop and discard mismatched NHCs.

## 2. Wire Encoding (Section 2.1)

The NHC attribute data comprises a next-hop header (using RFC 4760 Section 3 encoding) followed by one or more Characteristic TLVs:

- **Header:** `AFI` (2 octets) | `SAFI` (1 octet) | `Next Hop Len` (1 octet) | `Network Address of Next Hop` (variable).
- **Characteristic TLV:** `Characteristic Code` (2-octet uint16) | `Characteristic Length` (2-octet uint16; `0` means null value) | `Characteristic Value` (variable).

Encoding invariants:

- Speakers MUST NOT send duplicate TLVs with identical `(Code, Length, Value)`, though receivers MUST tolerate duplicates.
- Multiple TLVs with the same `Characteristic Code` and distinct values are allowed only as defined by that characteristic's specification.
- TLVs MUST be sorted in increasing order of `Characteristic Code` on send; receivers MUST accept TLVs in any order.
- NHC MUST NOT be sent with NLRI formats lacking a next hop (such as FlowSpec, RFC 8955).

## 3. Sending, Receiving, and Aggregation Rules (Sections 2.2-2.4)

### 3.1 Sending and Propagation

- **Originating:** Set the NHC header next hop equal to the route's advertised next hop `N`.
- **Propagating without changing `N`:** Propagate the NHC unchanged by default (with optional per-characteristic or per-session policy control).
- **Changing `N`:** MUST NOT propagate the received NHC unchanged; SHOULD construct a fresh NHC vouching only for characteristics the speaker supports.
- **Aggregation / Multipath (Section 2.2.2):** Only characteristics defining explicit aggregation rules may be included in an aggregate route's NHC; if none qualify, omit the NHC.
- **Anycast next hops (Section 2.2.4):** MUST NOT advertise a characteristic unless all nodes sharing the anycast next-hop IP support it.

### 3.2 Receiving and Route Selection

- **Semantic next-hop match:** Compare the NHC header address against the route's BGP next hop. If they do not match semantically (for example, matching the global IPv6 address even if a link-local address was stripped during IBGP propagation per RFC 2545), the NHC MUST be discarded without further processing (MAY be logged).
- **Unknown Characteristic Codes:** MUST be ignored; MUST NOT be treated as an error.
- **Route-selection loop prevention:** Presence of an NHC characteristic SHOULD NOT alter BGP route selection unless (a) tunneling is used to reach the next hop, (b) the route was learned via EBGP, or (c) explicit operator configuration guarantees AS-wide uniform interpretation.
- **Private / Experimental codes (Section 2.3.1):** On receipt from an external (non-confederation EBGP) peer, speakers SHOULD disregard and strip codes in the Private (`65400-65499`) and Experimental (`65500-65534`) ranges unless explicitly configured to accept them.

### 3.3 Error Handling (Section 2.4)

- **Malformed NHC length:** If `header_len + sum(4 + TLV_len) != Attribute Length`, handle via **attribute discard** (RFC 7606).
- **Empty NHC (zero TLVs):** MAY be treated as malformed; MUST NOT be propagated further.
- **Malformed individual TLV:** SHOULD ignore and remove only that TLV while processing remaining TLVs normally (unless overridden by the TLV's spec).

## 4. BGP Identifier Characteristic (`BGPID`, Section 3)

When a BGP route carries ONLY a link-local next hop (no global address), address collisions across adjacent peering links can cause false-positive semantic matches (Appendix A). To prevent this:

- Any speaker advertising a link-local-only next hop with an NHC MUST include the **BGPID TLV**:
  - `Characteristic Code = 3`, `Characteristic Length = 8`
  - Value: 4-octet `BGP Identifier` (RFC 4271/6286) + 4-octet `AS Number` (RFC 6793, matching the sender's OPEN to that peer).
- Receivers MUST fail the next-hop match if `BGPID` is absent on a link-local-only next hop or if its `(BGP Identifier, AS Number)` does not match the immediate peer's OPEN message.
- `BGPID` is malformed and MUST be disregarded if `Length != 8` or `BGP Identifier == 0`. Additional `BGPID` instances beyond the first MUST be disregarded and not propagated.

## 5. IANA and Security Considerations (Sections 4-5)

- **BGP Path Attributes:** Code **`39`** = `Next Hop-Dependent Characteristic (NHC)` (RFC 10093).
- **New Registry (`Next Hop-Dependent Characteristic Codes`, First Come First Served):**
  - `0`: Reserved; `1`: `ELCv3`; `2`: `NNHN`; `3`: `BGPID` (RFC 10093); `4`: `IFIT`; `5`: `AMetric`; `65400-65499`: Reserved for Private Use; `65500-65534`: Reserved for Experimental Use; `65535`: Reserved.
- **Security / Attribute Escape:** Because NHC embeds internal next-hop IPs and is optional transitive, NHC-unaware border routers can leak internal infrastructure addresses across AS boundaries (until reaching the first NHC-aware router, which discards on next-hop mismatch). Operators SHOULD filter NHC on EBGP borders with external administrative domains.
