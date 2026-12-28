# RFC 9878: Updates to Private Header (P-Header) Extension Usage in Session Initiation Protocol (SIP) Requests and Responses

- **RFC:** 9878
- **Title:** Updates to Private Header (P-Header) Extension Usage in Session Initiation Protocol (SIP) Requests and Responses
- **Category:** Informational (IETF Stream, SIPCORE Working Group / ART Area)
- **Published:** November 2025
- **Authors:** C. Holmberg, N. Biondic, G. Salgueiro, R. Jesske
- **Updates:** RFC 7315 (Section 5.7)
- **Obsoletes:** RFC 7976
- **DOI:** `10.17487/RFC9878`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9878/>
- **Related Standards:** RFC 3261 (SIP), RFC 7315 (3GPP SIP P-Headers), RFC 3455 (obsoleted by RFC 7315), 3GPP TS 23.228, 3GPP TS 24.229

## 1. Purpose and Scope (Sections 1, 2, 7)

RFC 7315 obsoleted RFC 3455 for 3GPP SIP Private Header ("P-Header") extensions, but introduced internal inconsistencies between Section 4 and Section 5.7. In addition, 3GPP IMS procedures (TS 24.229 and TS 23.228) require carrying certain P-Header fields in SIP requests and responses previously disallowed by RFC 7315.

RFC 9878 updates Section 5.7 of RFC 7315 and obsoletes RFC 7976. The key delta since RFC 7976 (Section 7) is permitting `P-Visited-Network-ID` in all non-100 (Trying) SIP response messages (except for excluded methods).

## 2. 3GPP IMS Use Cases Driving Updates (Section 2.3)

1. **`P-Access-Network-Info` in 2xx-triggered `ACK` (Section 2.3.2):**
   - Carries Network Provided Location Information (NPLI, 3GPP TS 23.228) tagged as `"network-provided"` (RFC 7315) for IMS Call Data Record (CDR) billing during bearer establishment, deactivation, or modification (e.g., QoS update for a newly negotiated codec).
   - When bearer modification is triggered upon receiving an SDP answer in a SIP `2xx` response to `INVITE`, a proxy may obtain NPLI and include `P-Access-Network-Info` in the subsequent SIP `ACK` request.
   - `P-Access-Network-Info` shall **not** be included in `ACK` requests triggered by non-`2xx` responses.
2. **`P-Charging-Vector` in 2xx-triggered `ACK` (Section 2.3.3):**
   - Carries Inter Operator Identifier (IOI) and `transit-ioi` parameters across multi-operator transit interconnects.
   - Because transit operators can be selected independently per SIP request and direction (by load, cost, percentage, or time of day), proxies receiving a 2xx-triggered `ACK` may include `P-Charging-Vector` in `ACK`.
   - `P-Charging-Vector` shall **not** be included in `ACK` requests triggered by non-`2xx` responses.

## 3. Authoritative Updated Usage Matrix for RFC 7315 Section 5.7 (Section 3)

| SIP P-Header Field              | Updated Allowed SIP Messages (RFC 9878 Section 3)                                                                                                         | Key Change vs. Original RFC 7315 Section 5.7                                                                                        |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `P-Associated-URI`              | SIP `REGISTER` `2xx` responses only                                                                                                                       | Removed erroneous allowance in `REGISTER` requests                                                                                  |
| `P-Called-Party-ID`             | SIP `INVITE`, `OPTIONS`, `PUBLISH`, `REFER`, `SUBSCRIBE`, and `MESSAGE` requests                                                                          | Removed allowance in SIP responses; added `REFER` (`PUBLISH` was intentional in RFC 7315)                                           |
| `P-Visited-Network-ID`          | All SIP requests and associated non-`100` responses **except** `ACK`, `BYE`, `CANCEL`, `NOTIFY`, `PRACK`, `INFO`, and `UPDATE`                            | Explicitly excludes `NOTIFY`, `PRACK`, `INFO`, `UPDATE` and `100` (Trying) responses; adds non-`100` responses (delta vs. RFC 7976) |
| `P-Access-Network-Info`         | All SIP requests and associated non-`100` responses **except** `CANCEL` requests, `CANCEL` responses, and `ACK` requests triggered by non-`2xx` responses | Added non-`100` responses and `2xx`-triggered `ACK` requests                                                                        |
| `P-Charging-Vector`             | All SIP requests and associated non-`100` responses **except** `CANCEL` requests, `CANCEL` responses, and `ACK` requests triggered by non-`2xx` responses | Added non-`100` responses; prohibited non-`2xx`-triggered `ACK` while allowing `2xx`-triggered `ACK`                                |
| `P-Charging-Function-Addresses` | All SIP methods and associated non-`100` responses **except** `CANCEL` requests, `CANCEL` responses, and `ACK` requests                                   | Added associated non-`100` responses                                                                                                |

## 4. Operational, Security, and IANA Considerations (Sections 4-6)

- **Operational Compatibility (Section 6):** Because these P-Headers are primarily deployed in 3GPP IMS networks already aligned with 3GPP TS 24.229, no backward-compatibility issues are expected.
- **Security and Privacy (Section 5):** All RFC 7315 trust-domain and privacy rules (sending only to trusted entities) extend to the newly permitted messages. Specifically, `P-Access-Network-Info` in `ACK` requests may carry privacy-sensitive user location data (RFC 7315 Section 6.4), and `P-Visited-Network-ID` in non-`100` responses inherits RFC 7315 Section 6.3 protections. Implementations must gracefully handle peers that have not yet adopted RFC 9878.
- **IANA (Section 4):** No IANA actions.
