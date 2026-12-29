# RFC 9549: Internationalization Updates to RFC 5280

## Document Metadata

| Field         | Value                                      |
| ------------- | ------------------------------------------ |
| RFC           | RFC 9549                                   |
| Title         | Internationalization Updates to RFC 5280   |
| Published     | March 2024                                 |
| Category      | Proposed Standard                          |
| Stream / WG   | IETF / LAMPS Working Group (Security Area) |
| Author        | R. Housley                                 |
| DOI           | 10.17487/RFC9549                           |
| Canonical URL | https://www.rfc-editor.org/info/rfc9549/   |
| Updates       | RFC 5280                                   |
| Obsoletes     | RFC 8399                                   |
| Tracking      | Refs #21513, Refs #18437, Refs #20785      |

## 1. Purpose and Critical Change Since RFC 8399

RFC 9549 updates RFC 5280 (Sections 1, 4.2.1.10, 7.2, 7.3, and 7.5) and obsoletes RFC 8399 to align X.509 certificate internationalization with **IDNA2008** (RFC 5890, RFC 5891, RFC 5892, RFC 5893; Punycode RFC 3492) and internationalized email addresses (`SmtpUTF8Mailbox` in `otherName`, RFC 8398).

Key architectural change from RFC 8399 (Section 1.2):

- **Elimination of A-label-to-U-label Conversion During Validation**: RFC 8399 required converting A-labels to U-labels when evaluating email name constraints, introducing implementation complexity and memory-safety risks (notably OpenSSL CVE-2022-3602).
- **Strict A-label Processing**: Under RFC 9549, **all Internationalized Domain Names (IDNs) are carried and processed strictly as A-labels (`xn--...`)** during certificate validation and name constraint matching.
- **IDNA2008 vs. UTS #46 Warning**: RFC 9549 explicitly notes that Unicode General Category `"Symbol, Other"` (`So`, including emoji such as U+1F0A1) is `DISALLOWED` under IDNA2008 even where permitted by UTS #46. Certificate validation follows IDNA2008.

## 2. Specific Normative Updates to RFC 5280 (Section 2)

### 2.1 Section 1 (Introduction / Normative References)

- Replaces the legacy IDNA2003 reference (RFC 3490) with IDNA2008 definitions and protocol rules in RFC 5890 and RFC 5891.

### 2.2 Section 4.2.1.10 (Name Constraints)

- **Removal of Per-Mailbox Email Constraints**: Per-mailbox constraints (such as `root@example.com`) are removed from email name constraints.
- **Host and Domain Subtree Only**: Email name constraints now specify only:
  - A specific host (`example.com`), or
  - A domain subtree (`.example.com`, with leading dot).
- **Uniform Application**: These host and domain-subtree constraints apply uniformly to both `rfc822Name` and `SmtpUTF8Mailbox` (`otherName`) subject alternative names.

### 2.3 Section 7.2 (`GeneralName` `dNSName`)

- `dNSName` is encoded as an `IA5String`.
- Any U-labels MUST be converted to A-labels (`xn--...`) per IDNA2008 before encoding into `dNSName`.
- **Equality Comparison**: Performed via case-insensitive exact match on the full ASCII DNS name (comparing A-labels directly).
- **Name Constraint Evaluation**: Performed via label-by-label case-insensitive exact match on the A-label DNS labels.
- **User Interface Display**: Applications and UIs SHOULD convert A-labels to U-labels when presenting domain names to human users (separate from cryptographic validation).

### 2.4 Section 7.3 (Distinguished Names -- `domainComponent`)

- Replaces the RFC 3490 `ToASCII` procedure with IDNA2008 conversion: all U-labels in `domainComponent` attributes MUST be converted to A-labels.

### 2.5 Section 7.5 (Internationalized Email Addresses)

RFC 9549 defines deterministic encoding and matching rules for email addresses in X.509 certificates:

| Local-Part Composition    | Certificate Field                         | Encoding Rules                                                                                                                 |
| ------------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| Strictly ASCII local-part | `rfc822Name` (`IA5String`)                | Host-part U-labels MUST be converted to A-labels                                                                               |
| Non-ASCII local-part      | `SmtpUTF8Mailbox` (`otherName`, RFC 8398) | UTF-8 conforming to RFC 6530/RFC 6531; MUST NOT contain UTF-8 BOM (RFC 3629); host-part U-labels MUST be converted to A-labels |

**Email Matching Rules**:

- **Local-part**: Exact octet/character match (case-sensitive comparison for `SmtpUTF8Mailbox` / local-part).
- **Host-part**: Case-insensitive ASCII comparison on the A-label domain form.

## 3. Security Considerations

- **Reduced Attack Surface in Path Validation**: Keeping all domain comparisons strictly in ASCII A-label form removes Punycode decoding from the security-critical certificate validation path, preventing buffer-handling and normalization bugs during name-constraint checks.
- **Homograph and Confusable Display**: While validation operates on A-labels, UI rendering of U-labels remains exposed to visual confusables; relying parties should apply standard IDN display safeguards when converting A-labels for presentation.
- **UTF-8 Normalization / BOM Rejection**: Rejecting UTF-8 Byte Order Marks (RFC 3629) in `SmtpUTF8Mailbox` avoids ambiguous encoding bypasses.

## 4. IANA Considerations

RFC 9549 has no IANA actions.

## 5. Verification and Conformance Checklist

- [ ] Reject or convert U-labels to A-labels (`xn--...`) before encoding `dNSName`, `domainComponent`, `rfc822Name`, and `SmtpUTF8Mailbox` host-parts.
- [ ] Enforce IDNA2008 rules (disallowing Unicode `So` symbols/emoji rather than applying permissive UTS #46 mappings).
- [ ] Evaluate `dNSName` and email host-part name constraints strictly on A-labels without A-label-to-U-label conversion.
- [ ] Apply email name constraints (host or `.domain` subtree only; no per-mailbox constraints) identically to `rfc822Name` and `SmtpUTF8Mailbox`.
- [ ] Reject `SmtpUTF8Mailbox` values containing a UTF-8 BOM (RFC 3629).

## 6. References

- RFC 9549: https://www.rfc-editor.org/info/rfc9549/
- RFC 5280 (Internet X.509 PKI Certificate and CRL Profile): https://www.rfc-editor.org/info/rfc5280/
- RFC 8398 (Internationalized Email Addresses in X.509 Certificates): https://www.rfc-editor.org/info/rfc8398/
- RFC 8399 (Obsoleted Internationalization Updates to RFC 5280): https://www.rfc-editor.org/info/rfc8399/
- RFC 5890 (IDNA Definitions): https://www.rfc-editor.org/info/rfc5890/
- RFC 5891 (IDNA Protocol): https://www.rfc-editor.org/info/rfc5891/
- RFC 3492 (Punycode): https://www.rfc-editor.org/info/rfc3492/
- RFC 3629 (UTF-8): https://www.rfc-editor.org/info/rfc3629/
