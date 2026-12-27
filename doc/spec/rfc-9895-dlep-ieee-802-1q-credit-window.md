# RFC 9895: Dynamic Link Exchange Protocol (DLEP) IEEE 802.1Q Aware Credit Window Extension

- **Status:** Proposed Standard (January 2026)
- **IETF Stream / WG / Area:** IETF / Mobile Ad-hoc Networks (MANET) WG / Routing Area (RTG)
- **Authors:** D. Wiggins, L. Berger, D. Eastlake 3rd (Ed.)
- **DOI:** `10.17487/RFC9895`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9895/>
- **Related Standards:** RFC 8175 (DLEP), IEEE 802.1Q-2022, RFC 9892 (DLEP Traffic Classification Data Item), RFC 9893 (DLEP Credit-Based Flow Control), RFC 9894 (DLEP Diffserv Aware Credit Window)

## 1. Purpose and Scope

RFC 9895 defines the **IEEE 802.1Q Aware Credit Window ("Ethernet Credit")** extension for DLEP. It combines the Ethernet Traffic Classification Sub-Data Item from RFC 9892 with the credit-window flow control messages and Data Items from RFC 9893 to provide router-to-modem credit-based flow control keyed on DLEP destinations, 12-bit IEEE 802.1Q VLAN Identifiers (VIDs), and 3-bit Priority Code Points (PCPs).

Credit windows may be shared across multiple destinations, VLANs, and PCPs, or dedicated to a specific destination, VLAN, and/or PCP, with optional wildcard matching for PCP or VID. When both Diffserv (RFC 9894) and Ethernet (RFC 9895) traffic classification are active on a flow, **Ethernet classification takes precedence** per RFC 9892 Section 2.3.1.

## 2. Extension Usage and Identification (Section 2)

- **DLEP Extension Type Value:** **`5`** (`IEEE 802.1Q Aware Credit Window`).
- **Negotiation:** Implementations MUST advertise Extension Type `5` in the DLEP **Extensions Supported Data Item** (RFC 8175 Section 13.6) during session initialization.
- **Emission Gate:** Extension Data Items MUST NOT be emitted unless the peer declared support during session initialization.
- **Mandatory Dependencies:** Any implementation advertising Extension Type `5` MUST support:
  1. All credit-window messages (`17`, `18`) and Data Items (`30`-`34`) defined in RFC 9893.
  2. The Traffic Classification Data Item (`29`) and **Ethernet Traffic Classification Sub-Data Item (`2`)** defined in RFC 9892, including all validation and receive-processing rules.

## 3. Management Considerations (Section 3)

- **Configurability:** Enabling/disabling the Ethernet Credit extension SHOULD be configurable on both modems and routers.
- **Modem Configuration:**
  - Modems SHOULD support configuring PCP-to-credit-window (queue) mappings.
  - Modems MAY support configuring PCP-to-credit-window mappings on a per-VLAN basis.
  - When VLANs are supported without PCP classification, modems SHOULD support configuring VLAN-to-credit-window mappings.
  - Modems MAY support configuring the number of advertised credit windows.
  - **VID Handling Note:** Per RFC 9892 Section 2.3, the 12-bit VID field uses `0x000` to ignore VID (wildcard), reserves `0xFFF`, and uses `0x001..0xFFE` for explicit VLAN IDs. (Note: RFC 9895 Section 3 prose references 16-bit hex notation `0x0000`/`0xFFFF`/`0x0001..0xFFFE` when summarizing RFC 9892; the wire field in RFC 9892 Section 2.3 is 12 bits.)
- **Router Capability Limits:** If advertised credit windows exceed router queue capacity, the router SHOULD use a subset or MAY reset the session indicating the extension is unsupported, logging the mismatch via standard network management mechanisms.
- **Hard Credit Invariant:** Whenever credit windows are active, the router MUST NOT transmit traffic to the modem unless sufficient credits are available.

## 4. Security and IANA Considerations

- **Security (Section 4):** Inherits all DLEP and credit-window security considerations from RFC 8175, RFC 9892, and RFC 9893 (such as injected messages resizing credit windows to cause denial of service). Because PCP/VID wildcards can inadvertently match unexpected or newly introduced flows, RFC 9895 **RECOMMENDS not using wildcards unless clearly needed**.
- **IANA Registration (Section 5):**
  - DLEP `Extension Type Values` registry: Code **`5`** -- `IEEE 802.1Q Aware Credit Window`.

## 5. Conformance Checklist

- [ ] Advertise and negotiate DLEP Extension Type `5` in Extensions Supported Data Item before emitting Ethernet Credit TLVs.
- [ ] Implement full RFC 9892 Ethernet (`Type 2`) VID/PCP classification and RFC 9893 credit-window state machine.
- [ ] Enforce Ethernet-over-Diffserv precedence whenever RFC 9894 is co-negotiated.
- [ ] Enforce zero-credit transmission gating and support PCP-only, VLAN-only, and per-VLAN PCP queue mappings.
