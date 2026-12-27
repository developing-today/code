# RFC 9918: Updates to Using NETCONF over TLS with Mutual X.509 Authentication

- **RFC:** [RFC 9918](https://www.rfc-editor.org/info/rfc9918/)
- **Status:** Proposed Standard (IETF Standards Track)
- **Published:** July 2026
- **Authors:** S. Turner, R. Housley
- **Working Group / Area:** Network Configuration (NETCONF) / Operations and Management Area (OPS)
- **Updates:** RFC 7589
- **DOI:** `10.17487/RFC9918`
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785` (Batch `21513-b726`, Track X `X961-X963`)

## 1. Scope and Purpose

RFC 7589 defines how to protect Network Configuration Protocol (NETCONF,
RFC 6241) messages using TLS 1.2 (RFC 5246) with mutual X.509 authentication
over TCP port 6513 (`netconf-tls`).

RFC 9918 updates RFC 7589 to:

1. Update TLS 1.2 cipher suite support requirements to reference BCP 195 (RFC 9325).
2. Add TLS 1.3 (RFC 9846) support and negotiation preference requirements.
3. Prohibit TLS 1.3 early data (0-RTT data) for NETCONF over TLS.
4. Update the IANA `netconf-tls` port registry entry to reference RFC 9918.

All other provisions of RFC 7589 remain unchanged, including connection
initiation, message framing, connection closure, certificate validation, server
identity checks, and client identity checks. Implementations supporting TLS 1.3
**SHOULD** also follow Sections 4 and 5 of RFC 7589.

## 2. Normative Requirements

### 2.1 Prohibition on TLS 1.3 Early Data (Section 3)

- NETCONF implementations that support TLS 1.3 or later **MUST NOT** use early
  data (0-RTT data).
- Early data in TLS 1.3 (RFC 9846) uses a shared PSK in the client's first
  flight and lacks forward secrecy and cross-connection replay protection
  (Section 2.3 of RFC 9846). Appendix F.5 of RFC 9846 confirms TLS 1.3 works
  without early data and forbids applications from enabling it without a
  dedicated profile.

### 2.2 TLS Version and Cipher Suite Requirements (Section 4)

| Protocol Version   | Normative Requirement                                                                                                        | Cipher Suite Policy                                                                                                                                                        |
| ------------------ | ---------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| TLS 1.2 (RFC 5246) | **MUST** support mutually authenticated TLS 1.2                                                                              | Recommended to support cipher suites in Section 4.2 of RFC 9325; **MAY** add other TLS 1.2 cipher suites providing mutual authentication and confidentiality per RFC 6241. |
| TLS 1.3 (RFC 9846) | **SHOULD** support mutually authenticated TLS 1.3; if implemented, **MUST** prefer negotiating TLS 1.3 over earlier versions | **REQUIRED** to support mandatory-to-implement cipher suites in Section 9.1 of RFC 9846; **MAY** add other suites providing mutual authentication and confidentiality.     |

## 3. Security Considerations (Section 5)

- Security considerations from RFC 6241 (NETCONF), RFC 7589, RFC 9325 (BCP 195),
  and RFC 9846 (TLS 1.3, when supported) apply.
- NETCONF implementations **SHOULD** follow BCP 195 (RFC 9325).
- Mutual X.509 authentication is mandatory: neither client nor server should
  establish a NETCONF-over-TLS-1.3 connection with an unknown, unexpected, or
  incorrectly identified peer (RFC 7589 Section 7).
- Deployments relying on a trusted CA list (RFC 5280) must restrict listed CAs
  to those issuing certificates solely to parties authorized to access NETCONF
  servers.
- Server identity verification (RFC 7589 Section 6) inherits the security
  considerations of RFC 9525 (Service Identity in TLS).

## 4. IANA Considerations (Section 6)

IANA updated the `netconf-tls` entry in the Service Name and Transport Protocol
Port Number Registry:

- **Service Name:** `netconf-tls`
- **Port Number:** `6513`
- **Transport Protocol:** `tcp`
- **Description:** `NETCONF over TLS`
- **Assignee:** IESG
- **Contact:** IETF Chair
- **Reference:** `RFC 7589, RFC 9918`

## 5. Normative References

- [RFC 2119](https://www.rfc-editor.org/info/rfc2119/) / [RFC 8174](https://www.rfc-editor.org/info/rfc8174/) (BCP 14)
- [RFC 5246](https://www.rfc-editor.org/info/rfc5246/) (TLS 1.2)
- [RFC 5280](https://www.rfc-editor.org/info/rfc5280/) (X.509 PKI Certificate and CRL Profile)
- [RFC 6241](https://www.rfc-editor.org/info/rfc6241/) (NETCONF)
- [RFC 7589](https://www.rfc-editor.org/info/rfc7589/) (NETCONF over TLS with Mutual X.509 Authentication)
- [RFC 9325](https://www.rfc-editor.org/info/rfc9325/) (BCP 195: Secure Use of TLS/DTLS)
- [RFC 9525](https://www.rfc-editor.org/info/rfc9525/) (Service Identity in TLS)
- [RFC 9846](https://www.rfc-editor.org/info/rfc9846/) (TLS 1.3)
