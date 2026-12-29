# RFC 9991: Domain-Based Message Authentication, Reporting, and Conformance (DMARC) Failure Reporting

- **Document:** [RFC 9991](https://www.rfc-editor.org/info/rfc9991/)
- **DOI:** `10.17487/RFC9991`
- **Status:** Proposed Standard (IETF Standards Track)
- **Date:** May 2026
- **Working Group / Area:** DMARC / Applications and Real-Time (ART)
- **Editors:** S. Jones (DMARC.org), A. Vesely (Tana)
- **Relationships:** Updates RFC 6591; Obsoletes RFC 7489; Companion specifications: RFC 9989 (DMARC), RFC 9990 (DMARC Aggregate Reporting)

## 1. Purpose and Scope

RFC 9991 specifies near-immediate, per-message failure (forensic) reporting for DMARC using the Abuse Reporting Format (ARF) authentication failure extension defined in RFC 6591. While RFC 9989 defines the core DMARC mechanism and RFC 9990 defines periodic aggregate reporting, RFC 9991 isolates failure reporting so domain owners can diagnose specific authentication or alignment failures when explicitly opted in via DNS policy tags, while documenting the substantial privacy and operational risks of transmitting message-level data.

## 2. Triggering, Policy Controls, and Rate Limiting

Failure reporting is requested in a domain owner's DMARC DNS record (RFC 9989 Section 4.7) via:

- **`ruf` tag:** One or more reporting URIs identifying where failure reports should be delivered.
- **`fo` tag:** Failure reporting options controlling which authentication failures trigger a report (for example, all underlying mechanisms failed, any single mechanism failed, DKIM-specific failure, or SPF-specific failure).

Normative generator obligations (Sections 2 and 3):

1. **Delivery Attempt:** A report generator MUST attempt delivery to every URI listed in `ruf` unless precluded by policy, verification failure, or rate limits.
2. **External Destination Verification:** Before sending reports to a domain other than the domain being reported on, the generator MUST verify external destination authorization (Section 5).
3. **Public Suffix Domains (`psd=y`):** Generators MUST NOT honor `ruf` tags in DMARC records carrying `psd=y` unless an explicit out-of-band agreement exists between the generator and the recipient.
4. **Rate Limiting:** Generators MUST apply rate limits to outgoing failure reports to prevent resource exhaustion and amplification abuse.
5. **Mechanism-Specific Reports:** In addition to DMARC failure reports, generators MAY issue mechanism-specific DKIM failure reports (RFC 6651) or SPF failure reports (RFC 6652) when configured and supported.

## 3. ARF Failure Report Format (Updates RFC 6591)

DMARC failure reports are formatted as multipart/report ARF messages (RFC 5965, RFC 6591) with `Feedback-Type: auth-failure` and the following DMARC-specific header fields in the machine-readable `message/feedback-report` part (Section 4):

| Field                       | Requirement                      | Semantics                                                                                                      |
| --------------------------- | -------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `Auth-Failure`              | REQUIRED                         | MUST carry the value `dmarc`.                                                                                  |
| `Identity-Alignment`        | REQUIRED (single appearance)     | Lists identifier-aligned mechanisms that failed authentication, or `none` if all aligned mechanisms succeeded. |
| `Delivery-Result`           | OPTIONAL                         | Indicates local disposition/delivery outcome (e.g., `delivered`, `reject`, `policy`).                          |
| `DKIM-Domain`               | REQUIRED on aligned DKIM failure | Domain (`d=`) of the failing DKIM signature aligned with the RFC5322.From domain.                              |
| `DKIM-Identity`             | REQUIRED on aligned DKIM failure | Agent/User Identifier (`i=`) of the failing aligned DKIM signature.                                            |
| `DKIM-Selector`             | REQUIRED on aligned DKIM failure | Selector (`s=`) of the failing aligned DKIM signature.                                                         |
| `DKIM-Canonicalized-Header` | OPTIONAL                         | Canonicalized header block for cryptographic failure debugging.                                                |
| `DKIM-Canonicalized-Body`   | OPTIONAL                         | Canonicalized body block for cryptographic failure debugging.                                                  |
| `SPF-DNS`                   | REQUIRED on aligned SPF failure  | DNS record(s) evaluated during the failing aligned SPF check.                                                  |
| `Source-Port`               | OPTIONAL                         | Client TCP source port per RFC 6692.                                                                           |

### 3.1 `Identity-Alignment` ABNF

RFC 9991 updates the `Identity-Alignment` ARF header field to a single-appearance field with the following ABNF:

```abnf
identity-alignment = "Identity-Alignment:" [CFWS]
                     ( "none" / dmarc-method
                       *( [CFWS] "," [CFWS] dmarc-method ) )
                     [CFWS]
dmarc-method       = "dkim" / "spf"
```

Each `dmarc-method` token (`dkim`, `spf`) may appear at most once in the comma-separated list. A value of `none` indicates that all aligned mechanisms succeeded (used when reporting non-alignment or diagnostic conditions).

### 3.2 Message Attachment Part and Redaction

- The final MIME part of the ARF report contains either `message/rfc822` (the full failing message) or `text/rfc822-headers` (headers only).
- Generators are encouraged to apply PII redaction guidance from RFC 6590 and prefer `text/rfc822-headers` whenever full body disclosure is unnecessary.

## 4. External Destination Verification and Transport

- **External Verification (Section 5):** Generators MUST execute the external reporting destination verification procedure defined in RFC 9990 Section 4, substituting the `ruf` reporting URI tag for `rua`.
- **Report Authentication and Loop Prevention:** Outgoing failure report mail streams SHOULD be DMARC-aligned (authenticated via DKIM and/or SPF aligned with the report generator's RFC5322.From domain) so consumers can verify authenticity and avoid automated mail loops.
- **Transport Confidentiality:** Because failure reports may expose message metadata or bodies, transport over TLS is strongly recommended.

## 5. IANA Considerations

IANA updates the `Identity-Alignment` entry in the **Feedback Report Header Fields** registry (under Mail Authentication Reporting Format (MARF) Parameters):

- **Field Name:** `Identity-Alignment`
- **Feedback-Type:** `auth-failure`
- **Multiple Appearances:** No
- **Status:** current
- **Reference:** RFC 9991

## 6. Privacy and Security Considerations

1. **PII / NPI Leakage:** Failure reports carry high risk of exposing personally identifiable information (PII), non-public information (NPI), confidential correspondence, and mailing-list/forwarding traffic to third parties or unintended report recipients. RFC 9991 strongly recommends using aggregate reports (RFC 9990) as the default operational signal, reserving failure reports for tightly scoped, redacted, TLS-protected diagnostics.
2. **Malicious Content Defanging:** Because failing messages frequently originate from phishing or malware campaigns, report generators SHOULD defang active links (for example, replacing `http` with `hxxp`) and strip potentially malicious attachments before embedding the message.
3. **Consumer Isolation:** Report consumers SHOULD isolate, sandbox, and segment incoming failure-report processing streams from ordinary user mail infrastructure.
4. **DoS and Flood Mitigation:** To defend against attacker-induced report storms, generators SHOULD aggregate identical incidents using the ARF `Incidents` header field (RFC 5965), buffer and deduplicate bursty failures, and enforce strict per-destination rate limits.
