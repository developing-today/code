# RFC 9885: Multi-Part TLVs in IS-IS

- **Identifier:** RFC 9885
- **Status:** Proposed Standard
- **Published:** October 2025
- **Working Group / Area:** Link State Routing (LSR) WG / Routing Area (RTG)
- **Authors:** P. Kaneriya, T. Li, A. Przygienda, S. Hegde, L. Ginsberg
- **DOI:** `10.17487/RFC9885`
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9885/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Purpose

Traditional IS-IS (ISO/IEC 10589) Type-Length-Value (TLV) tuples use a 1-octet Length field, capping each TLV payload at 255 octets. Growing traffic-engineering, segment-routing, and multi-topology deployments routinely exceed 255 octets per object. RFC 9885 codifies Multi-Part TLVs (MP-TLVs) -- advertising multiple TLV tuples with the same TLV type and object key -- as the standard backwards-compatible mechanism for extending 8-bit-length top-level TLVs and nested sub-TLVs in existing IS-IS PDUs (LSPs and IIHs), and establishes MP-TLV as the default extension mechanism for future IS-IS TLVs.

## 2. Multi-Part TLV Semantics and Key Identification

- **Definition:** Multiple TLV tuples carrying the same TLV type and the same object key (where applicable) within an IS-IS Hello (IIH) or across the set of LSPs for a given level form an MP-TLV.
- **Unchanged Wire Encoding:** MP-TLVs do not change TLV wire formats or key definitions. Examples of keys include:
  - List-only TLVs (e.g., BFD-Enabled TLV Type 148): correlated by TLV type alone.
  - Extended IS Reachability (Type 22): 7-octet System ID + pseudonode number plus present link identifier sub-TLVs (IPv4/IPv6 interface/neighbor addresses or Link Local/Remote Identifiers).
  - Extended IP Reachability (Type 135): 6-bit prefix length plus 0-4 octet IPv4 prefix.
- **Independent Parsability:** Each constituent TLV MUST be independently parsable. Splitting a single sub-TLV or data unit across multiple TLVs MUST NOT be done and yields an invalid encoding (handled per RFC 8918).

## 3. Receiver and Sender Procedures

### 3.1 Receiver Rules (Section 5)

1. **Accept All Parts:** A receiver MUST accept information across all parts regardless of arrival order, LSP fragment placement (same LSP or different LSPs), or IIH placement.
2. **No Minimum Length Check:** Receivers MUST NOT enforce a minimum length check (e.g., two 100-octet parts totaling under 255 octets MUST NOT be rejected).
3. **Logical Concatenation:** Replicated key information indicates that trailing data/sub-TLVs MUST be processed as if concatenated after a single copy of the key.
4. **Conflict Resolution:** Inconsistent non-key fixed fields (such as differing metrics) or conflicting singleton sub-TLVs across parts are errors. Unless the TLV specification defines custom handling, the receiver MUST use the first occurrence in the lowest-numbered LSP (or first occurrence in an IIH) and ignore subsequent occurrences.

### 3.2 Sender and Deployment Controls (Section 8)

- **Prefer Single TLV:** Implementations SHOULD NOT generate MP-TLVs unless MP-TLV is applicable and the payload exceeds 255 octets. If an existing LSP lacks room for a growing single TLV, the TLV SHOULD be moved to another LSP rather than split.
- **Per-Codepoint Controls & Mandatory Alarms:** Implementations SHOULD provide per-codepoint enable/disable controls for MP-TLV generation. Implementations supporting disablement MUST log when:
  1. An MP-TLV is received while MP-TLV use is disabled.
  2. Local LSP generation requires an MP-TLV while MP-TLV generation is disabled.
- Operators SHOULD NOT enable MP-TLV generation until all routers in the flooding domain support MP-TLV reception for the target codepoints, avoiding partial-deployment forwarding loops or traffic loss.

## 4. MP-TLV Capability Advertisement (Section 7)

RFC 9885 defines a new informational sub-TLV of the IS-IS Router CAPABILITY TLV (Type 242, RFC 7981):

- **Name:** `MP-TLV Support for TLVs with Implicit Support`
- **Type:** `30` (1 octet), **Length:** `0` (1 octet), **MP-TLV Applicability:** `N`
- **Scope:** Per-level (S-bit clear in Router CAPABILITY TLV).
- **Non-Normative Protocol Behavior:** Included for operator diagnostics only; IS-IS implementations MUST NOT alter transmission or reception behavior based on received Type 30 sub-TLVs.

## 5. Security and IANA Considerations

- **Security:** Introduces no new IS-IS security vulnerabilities; existing IS-IS authentication protections (ISO/IEC 10589, RFC 5304, RFC 5310) apply.
- **IANA:**
  - Registered Sub-TLV Type `30` in "IS-IS Sub-TLVs for IS-IS Router CAPABILITY TLV".
  - Added an `MP` (`Y`/`N`) applicability column across 14 registries in the "IS-IS TLV Codepoints" registry group (top-level TLVs plus neighbor, prefix, MT-Capability, Router CAPABILITY, BIER, SID/Label Binding, ASLA, AS-SRLG, SRv6, Flex-Algo, and Flood Reflection sub-TLV/sub-sub-TLV registries), marking `Y` for codepoints supporting sub-TLVs or unbounded attributes (e.g., Top-Level Types `7, 20, 21, 22, 23, 25, 27, 135, 138, 141, 142, 143, 144, 147, 148, 149, 150, 222, 223, 235, 236, 237, 238, 242, 251`).
