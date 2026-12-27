# RFC 9884: LSP Ping for Segment Routing Path Segment Identifier with MPLS Data Plane

- **Identifier:** RFC 9884
- **Status:** Proposed Standard
- **Published:** October 2025
- **Working Group / Area:** MPLS WG / Routing Area (RTG)
- **Authors:** X. Min, S. Peng, L. Gong, R. Gandhi, C. Pignataro
- **DOI:** `10.17487/RFC9884`
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9884/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Purpose

RFC 9884 defines Label Switched Path (LSP) Ping extensions (RFC 8029, RFC 8287) for verifying and isolating faults on Segment Routing MPLS (SR-MPLS) paths carrying a Path Segment Identifier (PSID, RFC 9545). A PSID is a single local label allocated from the egress node's SR Local Block (SRLB, RFC 8402), pushed by the ingress node immediately following the last label of the SR path, and popped by the egress node. LSP Traceroute is explicitly out of scope because transit nodes do not process PSIDs.

## 2. Path Segment ID Target FEC Stack Sub-TLVs

RFC 9884 defines six new Target FEC Stack sub-TLVs valid in Target FEC Stack TLV (Type 1), Reverse-Path Target FEC Stack TLV (Type 16), and Reply Path TLV (Type 21):

| Sub-Type | Sub-TLV Name                             | Value Length (octets) | Key Fields                                                                                                           |
| -------- | ---------------------------------------- | --------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `49`     | SR Policy Associated PSID - IPv4         | `12`                  | Headend (4B), Color (4B), Endpoint (4B)                                                                              |
| `50`     | SR Candidate Path Associated PSID - IPv4 | `40`                  | Headend (4B), Color (4B), Endpoint (4B), Protocol-Origin (1B), Reserved (3B), Originator (20B), Discriminator (4B)   |
| `51`     | SR Segment List Associated PSID - IPv4   | `44`                  | Type 50 fields + Segment-List-ID (4B)                                                                                |
| `52`     | SR Policy Associated PSID - IPv6         | `36`                  | Headend (16B), Color (4B), Endpoint (16B)                                                                            |
| `53`     | SR Candidate Path Associated PSID - IPv6 | `64`                  | Headend (16B), Color (4B), Endpoint (16B), Protocol-Origin (1B), Reserved (3B), Originator (20B), Discriminator (4B) |
| `54`     | SR Segment List Associated PSID - IPv6   | `68`                  | Type 53 fields + Segment-List-ID (4B)                                                                                |

### 2.1 Field Rules and Selection Precedence

- **Segment-List-ID (4 octets):** Uniquely identifies a segment list within a candidate path of an SR Policy (matching BGP, PCEP, and BGP-LS RFC 9857 signaling).
- **Protocol-Origin (1 octet):** Uses values from the IANA SR Policy Protocol Origin registry (RFC 9256 Section 2.3); unsupported values MUST cause responder validation to fail.
- **Reserved (3 octets):** MUST be set to zero on transmission and MUST be ignored upon receipt.
- **Selection Rules:**
  1. PSID identifying all segment lists in an SR Policy MUST use Type `49` (IPv4) or `52` (IPv6).
  2. PSID identifying all segment lists in an SR Candidate Path MUST use Type `50` (IPv4) or `53` (IPv6).
  3. PSID identifying a single segment list MUST use Type `51` (IPv4) or `54` (IPv6).
  4. PSID identifying a subset of segment lists in a candidate path or SR Policy MUST use multiple LSP Ping messages, each carrying one Type `51` or `54` sub-TLV.
  5. If multiple PSID sub-TLVs appear in one message, only the first sub-TLV is processed.

## 3. PSID FEC Validation Procedures (Step 4b)

RFC 9884 appends Step `4b` to Section 7.4 of RFC 8287 on the SR path endpoint responder:

1. **Malformed Sub-TLV:** If a PSID Target FEC Stack sub-TLV is malformed, the responder MUST send Return Code `1` ("Malformed echo request received").
2. **Egress Match (`Label-stack-depth == 1`):** Validate that the PSID is signaled or provisioned for the matching SR Policy (headend, color, endpoint), SR Candidate Path (+ originator, discriminator), or SR Segment List (+ segment-list-id).
   - On any mismatch, set `Best-return-code` to `10` ("Mapping for this FEC is not the given label at stack-depth `<RSC>`").
   - If all checks pass, set Return Code to `3` ("Replying router is an egress for the FEC at stack-depth `<RSC>`"), set `FEC-Status = 1`, and return.
3. **Reverse-Path / Reply Path Validation:** When carried in TLV Type 16 or Type 21 in an echo reply, the headend MUST run the same validation without setting a return code; on failure, the headend MUST drop the echo reply and SHOULD log/report an error.

## 4. Security and IANA Considerations

- **Security:** Inherits all MPLS LSP Ping security considerations from RFC 8029 Section 5 with no new attack surface introduced.
- **IANA:** Assigned Sub-Types `49` through `54` in the "Sub-TLVs for TLV Types 1, 16, and 21" registry under "Multiprotocol Label Switching (MPLS) Label Switched Paths (LSPs) Ping Parameters" (Standards Action range `0-16383`, requiring an error return if unrecognized).
