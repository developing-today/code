# RFC 9894: Dynamic Link Exchange Protocol (DLEP) Diffserv Aware Credit Window Extension

- **Status:** Proposed Standard (January 2026)
- **IETF Stream / WG / Area:** IETF / Mobile Ad-hoc Networks (MANET) WG / Routing Area (RTG)
- **Authors:** B. Cheng, D. Wiggins, L. Berger, D. Eastlake 3rd (Ed.)
- **DOI:** `10.17487/RFC9894`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9894/>
- **Related Standards:** RFC 8175 (DLEP), RFC 2475 (Diffserv Architecture), RFC 9892 (DLEP Traffic Classification Data Item), RFC 9893 (DLEP Credit-Based Flow Control), RFC 9895 (DLEP IEEE 802.1Q Aware Credit Window)

## 1. Purpose and Scope

RFC 9894 defines the **Diffserv Aware Credit Window ("DA Credit")** extension for DLEP. It combines the Diffserv Traffic Classification Sub-Data Item from RFC 9892 with the credit-window flow control messages and Data Items from RFC 9893 to enable router-to-modem flow control keyed on DLEP destinations and IP Differentiated Services Code Points (DSCPs, RFC 2475).

Credit windows may be shared across multiple destinations and DSCPs, dedicated to a single destination and/or DSCP, or configured with a wildcard (`Num DSCPs = 0` in RFC 9892) to catch unmatched DSCPs. When both Diffserv (RFC 9894) and IEEE 802.1Q Ethernet (RFC 9895) traffic classification apply to a flow, **Ethernet classification takes precedence** per RFC 9892 Section 2.3.1.

## 2. Extension Usage and Identification (Section 2)

- **DLEP Extension Type Value:** **`6`** (`Diffserv Aware Credit Window`).
- **Negotiation:** Implementations MUST advertise Extension Type `6` in the DLEP **Extensions Supported Data Item** (RFC 8175 Section 13.6) during session initialization.
- **Emission Gate:** A DLEP participant MUST NOT emit DA Credit extension Data Items unless its peer also declared Extension Type `6` during session initialization.
- **Mandatory Dependencies:** Any implementation advertising Extension Type `6` MUST support:
  1. All credit-window messages (`17`, `18`) and Data Items (`30`-`34`) defined in RFC 9893.
  2. The Traffic Classification Data Item (`29`) and **Diffserv Traffic Classification Sub-Data Item (`1`)** defined in RFC 9892, including all validation and receive-processing rules.

## 3. Management Considerations (Section 3)

- **Configurability:** Enabling/disabling the DA Credit extension SHOULD be configurable on both modems and routers (e.g., via CLI or YANG; YANG module definition is out of scope of RFC 9894).
- **Modem Configuration:**
  - Modems SHOULD support configuring mappings from DSCPs to credit windows (queues).
  - Modems MAY support configuring the number of credit windows advertised to a router.
- **Router Capability Limits:** If advertised credit windows or combinations (such as per-destination queues) exceed router capacity, the router SHOULD use a supported subset or MAY reset the session declaring the extension unsupported, reporting the mismatch via normal management logging/UI.
- **Hard Credit Invariant:** Whenever credit windows are active, the router MUST NOT transmit traffic to the modem for any flow lacking available credits.

## 4. Security and IANA Considerations

- **Security (Section 4):** Inherits all DLEP and credit-window threat models from RFC 8175, RFC 9892, and RFC 9893 (including denial-of-service via spoofed credit window resizing). Wildcards can inadvertently match unexpected or newly appearing traffic flows; RFC 9894 **RECOMMENDS not using wildcards unless needed**.
- **IANA Registration (Section 5):**
  - DLEP `Extension Type Values` registry: Code **`6`** -- `Diffserv Aware Credit Window`.

## 5. Conformance Checklist

- [ ] Advertise and negotiate DLEP Extension Type `6` in Extensions Supported Data Item before emitting DA Credit TLVs.
- [ ] Implement full RFC 9892 Diffserv (`Type 1`) classification and RFC 9893 credit-window state machine.
- [ ] Apply Ethernet-over-Diffserv precedence if RFC 9895 is also negotiated in the same session.
- [ ] Enforce zero-credit transmission gating and report router/modem queue-count mismatches cleanly.
