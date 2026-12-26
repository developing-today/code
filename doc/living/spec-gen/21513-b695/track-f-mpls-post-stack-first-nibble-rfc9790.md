# RFC 9790: IANA Registry and Processing Recommendations for the First Nibble Following a Label Stack

- **Batch / Track**: `21513-b695` / Track F (`F919-F921`)
- **Primary Source**: RFC 9790 -- _IANA Registry and Processing Recommendations for the First Nibble Following a Label Stack_ (K. Kompella, S. Bryant, M. Bocci, G. Mirsky, Ed., L. Andersson, J. Dong; IETF MPLS WG; July 2025; Proposed Standard; updates RFC 4928)
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9790/
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Core Definitions

An MPLS packet (Ethertype `0x8847`/`0x8848` on Ethernet; PPP `0x0281`/`0x0283`) consists of a Label Stack ending with `S=1`, an optional **Post-Stack Header (PSH)**, and an optional **Embedded Packet**. The **Post-stack First Nibble (PFN)** is the most significant 4 bits of the first octet immediately following the label stack.

- **Context-Dependent Interpretation**: The PFN alone **cannot** identify the embedded packet or PSH type. Correct interpretation of a PFN is only possible in the context established by the control or management plane for the preceding LSE(s) (for example, `0x0` is shared by PW Control Word, DetNet Control Word, and NSH payload). Because the 4-bit PFN space (16 values) is scarce, **reuse of PFN values across protocols is encouraged** when disambiguated by label context.
- **Registry Separation**: The IANA _Post-Stack First Nibble_ registry tracks PSH types, whereas the IANA _IP Version Numbers_ registry (RFC 2780) tracks IP header version numbers. Their only intersection is `0x4` and `0x6` reserved for legacy backward compatibility.

## 2. Deprecation of Heuristic ECMP Snooping and Updates to RFC 4928

Historically, routers snooped the PFN for `0x4` (IPv4) or `0x6` (IPv6) to hash IP 5-tuples for ECMP load balancing. Non-IP payloads without a PSH (such as Ethernet frames whose destination MAC OUI begins with `0x4` or `0x6`) were misclassified as IP, causing packet reordering and erratic load balancing (documented in RFC 8469).

- **Recommended Load Balancing**: Implementations SHOULD load-balance MPLS flows using a dedicated label -- specifically an **Entropy Label (EL)** (RFC 6790) or a **Flow-Aware Transport (FAT) Pseudowire Label** (RFC 6391) -- and SHOULD NOT guess the embedded payload type via PFN snooping.
- **Normative Updates to RFC 4928 (Section 3)**:
  1. **Mandatory Non-IP PSH**: _"Network equipment MUST use a PSH (Post-Stack Header) with a PFN (Post-stack First Nibble) value that is neither 0x4 nor 0x6 in all cases where the MPLS payload is neither an IPv6 nor an IPv4 packet."_
  2. **Heuristic Deprecation**: _"The practice of deducing the payload type based on the PFN value is deprecated to avoid inaccurate load balancing. This MUST NOT be part of new implementations or deployments. This also means that concerns about load balancing for future IP versions with a version number of 0x0 or 0x1 are no longer relevant."_
  3. **Abbreviations Appended to RFC 4928 Section 1.1**: `PSH: Post-Stack Header`, `PFN: Post-stack First Nibble`.
- **Evolution Path**: Gradually deprecate non-PSH encapsulations of non-IP data, cease heuristic PFN load balancing, and survey deployed equipment before eventually obsoleting PSHs used solely for ECMP avoidance.

## 3. IANA Post-Stack First Nibble Registry

RFC 9790 creates the **Post-Stack First Nibble** registry group and **Post-Stack First Nibble** registry under **Standards Action** (RFC 8126):

| PFN Value     | Protocol(s)        | Description                                                                         | Reference                      |
| ------------- | ------------------ | ----------------------------------------------------------------------------------- | ------------------------------ |
| `0x0`         | DetNet / NSH / PW  | DetNet Control Word / NSH Base Header (payload) / PW Control Word                   | RFC 8964 / RFC 8300 / RFC 4385 |
| `0x1`         | DetNet / MPLS / PW | DetNet Associated Channel / MPLS Generic Associated Channel / PW Associated Channel | RFC 9546 / RFC 5586 / RFC 4385 |
| `0x2`         | NSH                | NSH Base Header, OAM                                                                | RFC 8300                       |
| `0x3`         | --                 | Unassigned                                                                          | --                             |
| `0x4`         | --                 | Reserved (legacy IPv4 heuristic compatibility)                                      | RFC 9790                       |
| `0x5`         | BIER               | BIER Header                                                                         | RFC 8296                       |
| `0x6`         | --                 | Reserved (legacy IPv6 heuristic compatibility)                                      | RFC 9790                       |
| `0x7` - `0xF` | --                 | Unassigned                                                                          | --                             |

## 4. Security and Conformance Checks

- **Security Rationale**: Eliminating heuristic PFN misidentification prevents both inefficient multipathing and deeper data-plane parsing errors when MNA Post-Stack Data (RFC 9789) coexists with legacy PSHs.
- **Conformance Checks**:
  1. Confirm new MPLS forwarders MUST NOT deduce payload type from the PFN alone for ECMP hashing.
  2. Confirm every non-IPv4/non-IPv6 MPLS encapsulation carries a PSH whose PFN is neither `0x4` nor `0x6`.
  3. Confirm PSH parsers disambiguate shared PFNs (`0x0`, `0x1`) using control/management-plane label context rather than PFN value alone.
  4. Confirm any new PSH PFN allocation follows Standards Action in the IANA Post-Stack First Nibble registry.
