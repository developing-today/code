# RFC 9916: Updates to the Usage of TLS to Provide a Secure Transport for PCEP (PCEPS)

- **RFC:** [RFC 9916](https://www.rfc-editor.org/info/rfc9916/)
- **Status:** Proposed Standard (IETF Standards Track)
- **Published:** July 2026
- **Authors:** D. Dhody, S. Turner, R. Housley
- **Working Group / Area:** Path Computation Element (PCE) / Routing Area (RTG)
- **Updates:** RFC 8253
- **DOI:** `10.17487/RFC9916`
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785` (Batch `21513-b726`, Track V `V961-V963`)

## 1. Scope and Purpose

RFC 8253 defines PCEPS, the usage of Transport Layer Security (TLS) to provide a
secure transport for the Path Computation Element Communication Protocol (PCEP)
defined in RFC 5440. Section 3.4 of RFC 8253 specifies TLS connection
establishment restrictions for PCEPS.

RFC 9916 adds two normative connection establishment restrictions to Section 3.4
(Step 1) of RFC 8253:

1. Version negotiation preference when an implementation supports multiple TLS
   protocol versions (for example, TLS 1.2 per RFC 5246 and TLS 1.3 per
   RFC 9846).
2. Prohibition of TLS 1.3 early data (0-RTT data) for PCEPS connections.

All other provisions of RFC 8253 remain unchanged, including connection
initiation, message framing, connection closure, certificate validation, peer
identity verification, and failure handling.

## 2. Normative Requirements (RFC 9916 Section 3)

### 2.1 TLS Version Preference

- PCEPS implementations that support multiple versions of the TLS protocol
  **MUST** prefer to negotiate the latest version of the TLS protocol (see
  Section 4.2.1 of RFC 9846).
- Implementations supporting both TLS 1.2 (RFC 5246) and TLS 1.3 (RFC 9846)
  must therefore advertise and select TLS 1.3 whenever both peers support it.

### 2.2 Prohibition on TLS 1.3 Early Data (0-RTT)

- PCEPS implementations that support TLS 1.3 or later **MUST NOT** use early
  data (0-RTT data).
- Early data in TLS 1.3 (RFC 9846) allows a client to transmit application data
  in its first flight using a Pre-Shared Key (PSK) obtained externally or from a
  prior handshake.
- As documented in Section 2.3 of RFC 9846, early data has weaker security
  properties than standard TLS-protected traffic: it is not forward secret and
  lacks replay protection across connections. Appendix E.5 of RFC 9846 requires
  applications not to use early data without an explicit profile defining its
  safe use; PCEPS provides no such profile and disables early data unconditionally.
- TLS 1.3 operates normally without early data per Appendix F.5 of RFC 9846.

## 3. Compliance and Audit Checklist

| Check ID      | Requirement                                                 | Verification Target                                      |
| ------------- | ----------------------------------------------------------- | -------------------------------------------------------- |
| PCEPS-9916-01 | Prefer latest supported TLS version during handshake        | TLS client/server `supported_versions` negotiation order |
| PCEPS-9916-02 | Reject or disable TLS 1.3 `early_data` (0-RTT) extension    | TLS 1.3 session configuration and handshake tests        |
| PCEPS-9916-03 | Preserve RFC 8253 framing, identity, and failure rules      | Existing PCEPS TLS 1.2 / TLS 1.3 interoperability suite  |
| PCEPS-9916-04 | Follow BCP 195 (RFC 9325) secure TLS configuration guidance | Cipher suite and certificate validation policy checks    |

## 4. Security and IANA Considerations

- **Security Considerations (Section 4):** Security considerations from PCEP
  (RFC 5440, RFC 8231, RFC 8253, RFC 8281, RFC 8283), TLS 1.2 (RFC 5246),
  TLS 1.3 (RFC 9846), and BCP 195 TLS/DTLS recommendations (RFC 9325) apply in
  full. Disabling 0-RTT prevents replay of stateful PCE or LSP control messages
  (such as PCUpd, PCRpt, or PCInitiate) across connections.
- **IANA Considerations (Section 5):** None; RFC 9916 defines no IANA actions.

## 5. Normative References

- [RFC 2119](https://www.rfc-editor.org/info/rfc2119/) / [RFC 8174](https://www.rfc-editor.org/info/rfc8174/) (BCP 14 Requirement Keywords)
- [RFC 5246](https://www.rfc-editor.org/info/rfc5246/) (TLS 1.2)
- [RFC 5440](https://www.rfc-editor.org/info/rfc5440/) (PCEP)
- [RFC 8253](https://www.rfc-editor.org/info/rfc8253/) (PCEPS: Usage of TLS for PCEP)
- [RFC 9325](https://www.rfc-editor.org/info/rfc9325/) (BCP 195: Recommendations for Secure Use of TLS and DTLS)
- [RFC 9846](https://www.rfc-editor.org/info/rfc9846/) (TLS 1.3)
