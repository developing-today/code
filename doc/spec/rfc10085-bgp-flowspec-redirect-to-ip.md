# RFC 10085: BGP Flow Specification Redirect-to-IP Action

- **Document:** RFC 10085 (Proposed Standard, December 2026)
- **Authors:** J. Haas (HPE), W. Henderickx (Nokia), A. Simpson (Nokia)
- **Working Group / Area:** IDR (Inter-Domain Routing) / Routing Area (RTG)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10085/
- **DOI:** https://doi.org/10.17487/RFC10085
- **Related Specifications:** RFC 4360 (BGP Extended Communities), RFC 5065 (Confederations), RFC 5701 (IPv6 Extended Communities), RFC 7911 (ADD-PATH), RFC 8955 (FlowSpec IPv4), RFC 8956 (FlowSpec IPv6), RFC 9015 (SFC), RFC 9117 (Revised FlowSpec Validation), RFC 9774 (AS_SET Deprecation)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Motivation

BGP Flow Specification (RFC 8955 / RFC 8956) supports policy-based forwarding via `redirect-to-VRF`, which can be cumbersome in networks lacking Layer 3 VPN infrastructure. RFC 10085 defines two new transitive BGP extended communities -- **`redirect-to-IPv4`** and **`redirect-to-IPv6`** -- that redirect (`C = 0`) or copy (`C = 1`) matching traffic directly toward a specific unicast IP target address resolved via the router's next-hop database.

## 2. Extended Community Encodings and IANA Assignments (Sections 2 and 5)

| Action                              | Extended Community Registry                                              | Type / Sub-Type | Global Administrator                 | Local Administrator                                   |
| ----------------------------------- | ------------------------------------------------------------------------ | --------------- | ------------------------------------ | ----------------------------------------------------- |
| Flow Specification Redirect-to-IPv4 | Transitive IPv4-Address-Specific Extended Community Sub-Types (RFC 4360) | Sub-Type `0x0c` | 4-octet IPv4 unicast target address  | 2 octets: 15 Reserved bits (`0`) + LSB `C` (Copy) bit |
| Flow Specification Redirect-to-IPv6 | Transitive IPv6-Address-Specific Extended Community Types (RFC 5701)     | Type `0x000c`   | 16-octet IPv6 unicast target address | 2 octets: 15 Reserved bits (`0`) + LSB `C` (Copy) bit |

- **`C` (Copy) Bit (LSB of Local Administrator):**
  - `C = 0`: Redirect matching traffic stream to the target address (terminating action).
  - `C = 1`: Forward original traffic normally and send copies of matching packets to the target address (non-terminating action).
- **Reserved Bits:** All 15 other bits in the 2-octet Local Administrator sub-field **MUST** be set to `0` by the originator and ignored by receivers.

## 3. Validation Procedures (Section 2.1)

- Standard FlowSpec validation (RFC 8955 / RFC 8956 / RFC 9117) **MUST** apply by default. It **MUST** be possible to disable the additional redirect-to-IP validation checks on a per-EBGP session basis.
- **`AS_SET` / `AS_CONFED_SET` Rejection:** If the FlowSpec route has a nonempty `AS_PATH` containing any `AS_SET` or `AS_CONFED_SET` segment, the redirect-to-IP extended community is **invalid** (aligned with RFC 9774 Section 3).
- **Origin-AS Matching (Section 2.1.1):**
  - Empty/null `AS_PATH` (or local-confederation-only `AS_PATH`, RFC 5065) + non-BGP resolving route -> **valid**.
  - Empty/null/confed-only `AS_PATH` + BGP resolving route with empty/null/confed-only `AS_PATH` -> **valid**.
  - Empty/null/confed-only `AS_PATH` + BGP resolving route originated outside local AS/confederation -> **invalid**.
  - Nonempty `AS_PATH` (origin AS = `X`) + BGP resolving route with origin AS = `X` -> **valid**.
  - Nonempty `AS_PATH` (origin AS = `X`) + BGP resolving route with origin AS != `X`, or empty/confed-only `AS_PATH`, or non-BGP resolving route -> **invalid**.
- **Invalid Action:** Any invalid redirect-to-IP extended community **MUST** be ignored as if absent when validation is enabled.

## 4. Forwarding, Multipath, and Action Interactions (Section 2.2)

- **Target Resolution & ECMP:** Resolve the target address via longest-prefix match in the next-hop database; if invalid or unreachable, the extended community **MUST** be ignored. Load-share across ECMP next hops, multiple redirect-to-IP communities, and multipath/ADD-PATH FlowSpec routes.
- **Cross-AFI:** Implementations **MAY** redirect/copy traffic from one AFI to a target address in another AFI.
- **Mixed `C = 0` and `C = 1` Conflict:** If unable to both redirect and copy the same packet, implementations **SHOULD** ignore `C = 0` communities (favoring copy for operational visibility) and **SHOULD** log the conflict.
- **Interaction with `redirect-to-VRF` (Section 2.2.1):** Look up redirect-to-IP target addresses inside the FIB of the target VRF (when multiple `redirect-to-VRF` communities exist, select the highest unsigned 64-bit network-byte-order value). If combined execution is unsupported, prefer `redirect-to-VRF` alone.
- **Interaction with Other FlowSpec Actions (Section 2.2.2):**
  - Traffic Rate in bytes/packets (RFC 8955 Sections 7.1, 7.2), Traffic Marking (Section 7.5), and SFC classifier (RFC 9015 Section 7.4): **ignored** for redirected/copied traffic.
  - Terminal Action (`T` bit, Section 7.3): Redirection (`C = 0`) is terminating (`T = 1` ignored); Copying (`C = 1`) is non-terminating (`T` bit respected).
  - Sampling (Section 7.3): **MAY** be applied alongside redirection/copying.
  - Redirect-to-IP takes precedence over other redirection extended community types unless explicitly specified otherwise.

## 5. Security and Operational Considerations (Sections 3 and 4)

- **Traffic Concentration & Silent Interception:** Malicious originators can funnel multi-router traffic to a single next hop (DoS) or silently intercept flows via `C = 1` without disrupting normal forwarding; Section 2.1 validation mitigates cross-AS abuse.
- **Diagnostics & Rate-Limited Logging:** Implementations **SHOULD** expose validation diagnostics and per-community target resolution status, and **MUST** rate-limit validation/resolution logs under high routing churn.

## 6. Conformance Checklist

1. Encode `redirect-to-IPv4` (Sub-Type `0x0c`) and `redirect-to-IPv6` (Type `0x000c`) with 15 zeroed reserved bits and LSB `C` bit.
2. Enforce Section 2.1 origin-AS and `AS_SET`/`AS_CONFED_SET` validation by default with a per-EBGP disable knob, ignoring invalid or unresolvable communities.
3. Respect `C = 0` vs. `C = 1` terminal/non-terminal semantics, `redirect-to-VRF` target-FIB resolution, and rate-limited operational logging.
