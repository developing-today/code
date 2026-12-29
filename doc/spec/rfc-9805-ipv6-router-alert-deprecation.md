# RFC 9805: Deprecation of the IPv6 Router Alert Option for New Protocols

- **Status:** Proposed Standard (June 2025)
- **Author:** R. Bonica (IETF 6MAN, Internet Area)
- **Updates:** RFC 2711
- **Related Specifications:** RFC 6192, RFC 6398, RFC 8200, RFC 9673
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9805/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Normative Rule

RFC 9805 updates RFC 2711 by deprecating the IPv6 Router Alert option (carried in the IPv6 Hop-by-Hop Options extension header, RFC 8200) for all newly standardized protocols:

- **New Protocols:** New protocols standardized in the future **MUST NOT** use the IPv6 Router Alert option.
- **Existing Protocols:** Existing protocols listed in Appendix A of RFC 9805 **MAY** continue to use the IPv6 Router Alert option, including in future versions, referencing RFC 2711 for wire-format details.

## 2. Operational and Security Drivers

- **Control-Plane DoS Exposure (RFC 6398):** The IPv6 Router Alert option provides no universal, reliable mechanism to separate legitimate router-alert packets from unwanted traffic, exposing general-purpose router control-plane CPUs (as opposed to ASIC/NP forwarding planes) to flooding.
- **ACL Filtering Cost (RFC 6192):** Control-plane protection ACLs operate efficiently on fixed-offset header fields, but become operationally complex and computationally expensive when forced to parse variable Hop-by-Hop Options headers.
- **Edge Dropping and RFC 9673 Alignment:** Operators commonly mitigate risk by ignoring Router Alert or dropping/rate-limiting Hop-by-Hop Options headers at network edges. RFC 9673 eliminates control-plane hop-by-hop processing except for the legacy Router Alert exception; deprecating it for new protocols prevents that exception from expanding.

## 3. Exhaustive Legacy Protocol List (Appendix A)

| Protocol                                       | References                             | Application / Deployment Status                                                           |
| ---------------------------------------------- | -------------------------------------- | ----------------------------------------------------------------------------------------- |
| Multicast Listener Discovery Version 2 (MLDv2) | RFC 9777                               | IPv6 Multicast (widely deployed; future replacement without Router Alert out of scope)    |
| Multicast Router Discovery (MRD)               | RFC 4286                               | IPv6 Multicast (widely deployed; future replacement without Router Alert out of scope)    |
| Pragmatic General Multicast (PGM)              | RFC 3208                               | IPv6 Multicast (experimental; no known IPv6 implementations)                              |
| MPLS Ping                                      | RFC 7506, RFC 8029, RFC 9570           | MPLS OAM (Router Alert use already deprecated by RFC 9570; no known IPv6 implementations) |
| Resource Reservation Protocol (RSVP)           | RFC 3175, RFC 5946, RFC 6016, RFC 6401 | Intserv (RFC 1633) and MPLS (RFC 3031)                                                    |
| Next Steps in Signaling (NSIS)                 | RFC 4080, RFC 5971, RFC 5979           | NSIS (experimental; not widely deployed)                                                  |

## 4. IANA Considerations

1. **Destination Options and Hop-by-Hop Options Registry:** IANA marked the IPv6 Router Alert option as `"DEPRECATED for New Protocols"` and added RFC 9805 as a reference.
2. **IPv6 Router Alert Option Values Registry:** IANA closed the registry to new allocations, added RFC 9805 as a reference, and changed experimental codepoints to `"Reserved"` (no longer available for experimentation).

## 5. Conformance Checklist

1. Reject any new protocol design proposal that relies on the IPv6 Router Alert option.
2. Do not allocate or use experimental IPv6 Router Alert option values (now Reserved).
3. Maintain legacy interoperability only for deployed Appendix A protocols (primarily MLDv2 and MRD) alongside RFC 6192 control-plane protection.
