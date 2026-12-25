# Research Supplement: IETF RFC 9598 - Internationalized Email Addresses in X.509 Certificates

- **Batch / Track**: `21513-b655` / Track H (`H865-H867`)
- **Primary Source**: IETF RFC 9598, *Internationalized Email Addresses in X.509 Certificates* (Proposed Standard, Security Area, A. Melnikov, W. Chuang, C. Bonnell, May 2024; updates RFC 5280, obsoletes RFC 8398)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9598/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

Standard X.509 `rfc822Name` Subject Alternative Name (SAN) entries are limited to ASCII (`IA5String`) and cannot natively carry Email Address Internationalization (EAI) UTF-8 local-parts. RFC 9598 updates RFC 5280 and obsoletes RFC 8398 by specifying the `SmtpUTF8Mailbox` `otherName` form for X.509 `subjectAltName` and `issuerAltName` extensions and tightening domain encoding rules to eliminate Unicode-to-ASCII conversion ambiguities.

## 2. Normative Specification Summary

### 2.1 `SmtpUTF8Mailbox` Syntax and IDNA2008 Conformance

- `SmtpUTF8Mailbox` is encoded as an ASN.1 **`UTF8String`** inside an `otherName` entry of `subjectAltName` or `issuerAltName`.
- Consistent with `rfc822Name` in RFC 5280, `SmtpUTF8Mailbox` carries an envelope Mailbox only: no display-name phrase before it, no parenthesized comments after it, and no surrounding `<` or `>` angle brackets.
- Multiple email addresses MUST be represented as separate `subjectAltName` or `issuerAltName` entries rather than packed into a single `SmtpUTF8Mailbox`.
- **Key Change from RFC 8398 (IDNA2008 / A-Label Requirement)**:
  - All email address domains in X.509 certificates MUST conform to IDNA2008 (RFC 5890).
  - Domain labels in `SmtpUTF8Mailbox` (and `rfc822Name`) **SHALL be encoded as LDH labels**; in particular, internationalized domain labels **SHALL NOT be encoded as U-labels** and MUST instead be encoded in their **A-label** (ASCII Punycode) representation.

### 2.2 Equivalence Matching Procedure

- Comparing two `SmtpUTF8Mailbox` values splits into a domain-part normalization step and a UTF-8 local-part comparison:
  1. Detect any U-labels in the domain part (RFC 5891 Section 5.1) and convert them to A-labels (RFC 5891 Section 5.5).
  2. Convert all uppercase ASCII letters in NR-LDH and A-label domain labels to lowercase.
  3. Keep the Local-part in UTF-8 without case folding, and compare the resulting normalized strings **octet for octet**.

## 3. Architectural Relevance to `developing-today/code`

1. **Eliminating Homoglyph & Conversion Drift in PKI**: Requiring A-labels in certificate domain parts while keeping local-parts as exact UTF-8 prevents mismatch bugs between certificate issuance, validation, and DNS lookup layers.
2. **Deterministic Octet-for-Octet Matching**: Separating case-insensitive LDH/A-label domain normalization from exact UTF-8 local-part comparison provides a clear, testable rule for identity binding and S/MIME validation.
3. **Strict Multi-Value Representation**: Enforcing one mailbox per SAN entry prevents delimiter-injection ambiguities in identity parsers.

## 4. Verification Checklist for Downstream Implementers

- Reject `SmtpUTF8Mailbox` values containing display phrases, comments, angle brackets, or raw U-labels in the domain part.
- Verify domain comparison converts any U-labels to A-labels and lowercases ASCII domain labels before octet-for-octet comparison.
- Confirm local-part matching preserves UTF-8 bytes verbatim without ASCII case-folding.
