# Research Supplement: IETF RFC 9672 -- Transferring Opportunistic Wireless Encryption to the IEEE 802.11 Working Group

- **Batch / Track / Cells**: `21513-b671` / Track G / `G886-G888`
- **Primary Source**: IETF RFC 9672, _Transferring Opportunistic Wireless Encryption to the IEEE 802.11 Working Group_ (https://www.rfc-editor.org/info/rfc9672/)
- **Metadata**: Informational | December 2024 | Authors: W. Kumari (Google, LLC), D. Harkins (Hewlett-Packard Enterprise) | Individual Submission (IETF Stream) | DOI: `10.17487/RFC9672` | Updates: RFC 8110
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9672 formally records IETF community consensus transferring ongoing maintenance and future development of Opportunistic Wireless Encryption (OWE, originally specified in RFC 8110, March 2017) to the IEEE 802.11 Working Group. OWE (also deployed and certified as Wi-Fi CERTIFIED Enhanced Open) is an opportunistic security mode (per RFC 7435) for IEEE Std 802.11 that encrypts wireless traffic for unauthenticated clients without requiring a pre-shared key or user credentials.

## 2. Protocol Governance and Transfer Mechanics

### 2.1 Motivation for Transfer

- Since publication of RFC 8110, OWE has achieved broad implementation and deployment across Wi-Fi access points and client stations.
- In May 2024, the IEEE 802.11 Working Group issued an IETF Liaison Statement (`https://datatracker.ietf.org/liaison/1929/`) requesting authority to maintain and evolve OWE directly so that OWE remains synchronized with evolving IEEE 802.11 amendments and baseline specifications.

### 2.2 Scope of Maintenance Transfer (Section 2)

- RFC 9672 formally updates RFC 8110 to record IETF concurrence that all future evolution, errata handling, and protocol extensions for OWE occur inside the IEEE 802.11 Working Group.
- IEEE 802.11 will duplicate the RFC 8110 protocol specification into IEEE documentation so that the IEEE document alone is self-contained and sufficient to implement, maintain, and modify OWE under IEEE policies and procedures.

## 3. Security and IANA Considerations

| Area                                  | RFC 9672 Disposition                                                                                                                                                                        |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Wire protocol / cryptographic changes | None; RFC 9672 is purely a maintenance handoff notice updating RFC 8110.                                                                                                                    |
| New security considerations           | None introduced beyond RFC 8110 and RFC 7435 opportunistic security trade-offs (protects against passive eavesdropping on open networks, does not authenticate the access point or client). |
| IANA actions                          | None (Section 4).                                                                                                                                                                           |

## 4. Relevance to `developing-today/code` Spec Governance

1. **Authoritative Reference Tracking**: Any wireless transport, local-mesh, or captive-portal documentation referencing OWE / Enhanced Open should cite IEEE Std 802.11 for current normative behavior while noting RFC 8110 + RFC 9672 for historical IETF provenance.
2. **Standards Handoff Pattern**: RFC 9672 illustrates a clean cross-SDO maintenance transfer: explicit liaison statement, single-document update to the prior RFC, and self-contained duplication at the receiving SDO to avoid split normative authority.

## 5. References

- RFC 9672: https://www.rfc-editor.org/info/rfc9672/
- RFC 8110 (Opportunistic Wireless Encryption): https://www.rfc-editor.org/info/rfc8110
- RFC 7435 (Opportunistic Security): https://www.rfc-editor.org/info/rfc7435
- IETF Liaison Statement 1929 (May 2024): https://datatracker.ietf.org/liaison/1929/
