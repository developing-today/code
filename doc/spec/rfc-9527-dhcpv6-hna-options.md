# RFC 9527: DHCPv6 Options for the Homenet Naming Authority

- **RFC:** [RFC 9527](https://www.rfc-editor.org/info/rfc9527/)
- **DOI:** `10.17487/RFC9527`
- **Status:** Proposed Standard (HOMENET Working Group, Internet Area)
- **Published:** January 2024
- **Authors:** D. Migault, R. Weber, T. Mrugalski
- **Scope:** Defines three DHCPv6 options and a new IANA `Supported Transport` registry enabling zero-configuration provisioning of a Homenet Naming Authority (HNA) with a DNS Outsourcing Infrastructure (DOI) per RFC 9526.

## 1. Provisioning Overview

When an ISP delegates an IPv6 prefix via DHCPv6 (RFC 8415) and operates a Distribution Manager (DM) and/or Reverse Distribution Manager (RDM) for its subscribers, RFC 9527 lets the DHCPv6 client (typically colocated with the HNA on the CPE router) automatically discover the mandatory RFC 9526 parameters:

1. The DHCPv6 client requests option codes `145`, `146`, and `147` in its Option Request Option (ORO, RFC 8415 Sections 18.2 and 21.7).
2. The DHCPv6 server responds with the configured options matching the identified homenet (RFC 8415 Section 18.3).
3. The DHCPv6 client passes the parameters to the HNA, which authenticates to the DM/RDM (RFC 9526 Section 6.6) and outsources the forward and/or reverse Public Homenet Zones.
4. DHCPv6 relay agents require no special handling.

## 2. DHCPv6 Option Definitions (Section 4)

All FQDN payloads are encoded per RFC 8415 Section 10. Explicit port numbers are omitted; endpoints use the default port defined for the indicated transport (`853` for `DomTLS` per RFC 7858 and RFC 9103) unless configured out-of-band.

### 2.1 `OPTION_REGISTERED_DOMAIN` (Code 145)

- **Client ORO:** Yes | **Singleton Option:** No (multiple registered domains permitted)
- **Wire Format:** `option-code (16 bits = 145)` | `option-len (16 bits)` | `Registered Homenet Domain (variable FQDN)`
- **Semantics:** Carries the FQDN of the Registered Homenet Domain associated with the home network.

### 2.2 `OPTION_FORWARD_DIST_MANAGER` (Code 146)

- **Client ORO:** Yes | **Singleton Option:** Yes
- **Wire Format:** `option-code (16 bits = 146)` | `option-len (16 bits)` | `Supported Transport (16 bits)` | `Distribution Manager FQDN (variable FQDN)`
- **Semantics:** Identifies the forward Distribution Manager FQDN and supported transport bitmask. The `DomTLS` bit (bit 0) MUST be set.

### 2.3 `OPTION_REVERSE_DIST_MANAGER` (Code 147)

- **Client ORO:** Yes | **Singleton Option:** Yes
- **Wire Format:** `option-code (16 bits = 147)` | `option-len (16 bits)` | `Supported Transport (16 bits)` | `Reverse Distribution Manager FQDN (variable FQDN)`
- **Semantics:** Identifies the Reverse Distribution Manager (RDM) FQDN and supported transport bitmask. The `DomTLS` bit (bit 0) MUST be set.

### 2.4 `Supported Transport` Bitmask (Section 4.4)

A 16-bit field where each bit set to `1` indicates support for a transport protocol. For `DomTLS` alone, the value is `0x0001` (bit 0 = 1, bits 1-15 = 0).

## 3. Deployment Scenarios (Appendix A)

- **Base ISP Scenario (A.1):** ISP manages DHCPv6, DM, and RDM, providing zero-config provisioning under an ISP-assigned domain (`foo.example`).
- **Third-Party Domain Redirection (A.2):** User owns `example.com` and points it via `CNAME`/`DNAME` (RFC 6672) to the ISP-managed `foo.example` while retaining zero-config updates.
- **Third-Party DNS Infrastructure (A.3):** Forward zone outsourced to a third-party DM while the ISP retains RDM/reverse zone authority for the delegated IPv6 prefix.
- **Multiple ISPs (A.4):** Fully compatible; the HNA either manages multiple Registered Homenet Domains (one per ISP) or uses a single third-party forward DOI while maintaining per-ISP reverse zones.

## 4. IANA Considerations

### DHCPv6 Option Codes (`dhcpv6-parameters`)

| Value | Description                   | Client ORO | Singleton Option | Reference             |
| ----- | ----------------------------- | ---------- | ---------------- | --------------------- |
| `145` | `OPTION_REGISTERED_DOMAIN`    | Yes        | No               | RFC 9527, Section 4.1 |
| `146` | `OPTION_FORWARD_DIST_MANAGER` | Yes        | Yes              | RFC 9527, Section 4.2 |
| `147` | `OPTION_REVERSE_DIST_MANAGER` | Yes        | Yes              | RFC 9527, Section 4.3 |

### New Registry: `Supported Transport` (under `dhcpv6-parameters`)

Registration policy: **RFC Required** (RFC 8126); format/policy changes managed by IETF via IESG.

| Bit Position (LSB to MSB) | Transport Protocol Description      | Mnemonic | Reference |
| ------------------------- | ----------------------------------- | -------- | --------- |
| `0`                       | DNS over mutually authenticated TLS | `DomTLS` | RFC 9527  |
| `1-15`                    | Unassigned                          | --       | --        |

## 5. Security Considerations

DHCPv6 security considerations from RFC 8415 apply; trust in the provisioned DOI parameters matches the trust placed in ISP-provisioned IP prefixes. Even when an ISP identifies an HNA by physical wire line, TLS remains mandatory on the RFC 9526 channels (a self-signed HNA certificate MAY be used where link-layer authentication suffices).
