# Research Supplement: RFC 9495 -- DNS CAA Processing for Email Addresses (`issuemail`)

- **Batch**: `21513-b539` (`code-producer-seat`)
- **Track / Cells**: Track E (`E715-E717`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9495, _Certification Authority Authorization (CAA) Processing for Email Addresses_ (C. Bonnell, October 2023): <https://www.rfc-editor.org/info/rfc9495/>

## 1. Overview and Motivation

RFC 8659 defines the DNS Certification Authority Authorization (CAA) resource record (`issue` and `issuewild`) for restricting which Certification Authorities (CAs) may issue TLS server certificates for a domain. Prior to RFC 9495, domain owners had no standardized CAA mechanism to govern S/MIME certificates certifying email addresses under their domain. RFC 9495 introduces the `issuemail` CAA Property Tag (Standards Track, LAMPS Working Group) to close that gap.

## 2. Certificate Scope Covered by `issuemail`

A CA MUST perform `issuemail` CAA processing prior to issuing any certificate that simultaneously contains:

1. The `id-kp-emailProtection` key purpose in the `extendedKeyUsage` (EKU) extension, **and**
2. At least one `rfc822Name` or `otherName` of type `id-on-SmtpUTF8Mailbox` in the `subjectAltName` extension whose domain part matches the subject domain.

## 3. Syntax and Relevant RRSet Discovery

The `issuemail` property value follows the same ABNF structure as the RFC 8659 `issue` property value: an optional `issuer-domain-name` followed by optional semicolon-delimited `parameter` (`tag=value`) pairs.

- **Discovery algorithm**: Before issuance, the CA MUST locate the Relevant RRSet using the exact DNS tree-climbing algorithm specified in Section 3 of RFC 8659, starting at the domain part of the email address.
- **No `issuemail` properties present**: If the Relevant RRSet contains `issue` or `issuewild` records but zero `issuemail` records, RFC 9495 imposes **no** restriction on email certificate issuance (unless an unrecognized critical property flag blocks issuance per RFC 8659).
- **Explicit prohibition**: Publishing an `issuemail` record with an empty `issuer-domain-name` (conventionally `;`) explicitly forbids all CAs from issuing S/MIME email certificates for that domain:

```text
mail.client.example.  CAA  0 issuemail ";"
```

- **Explicit authorization**: Listing one or more CA issuer-domain-names authorizes only those CAs (subject to any CA-recognized parameters):

```text
mail.client.example.  CAA  0 issuemail "authority.example"
```

- **Multiple `issuemail` records**: Authorization is additive (logical OR across matching `issuemail` properties in the Relevant RRSet).
- **Malformed `issuemail` values**: A syntactically malformed `issuemail` property does not grant authorization to any CA; if no other valid `issuemail` property matches the requesting CA, issuance MUST be refused.

## 4. Interaction with Critical Flags and DNSSEC

- Setting the CAA critical flag (bit 0, value `128`) on `issuemail` ensures CAs that do not recognize `issuemail` must abort issuance rather than ignoring the record.
- Because CAA lookup depends on DNS integrity, domain operators should sign zones with DNSSEC and CAs should validate CAA responses from multiple network vantage points to mitigate on-path DNS spoofing.

## 5. Operational Checklist for Domain Operators

1. Audit existing `CAA` RRSets on apex and mail subdomains; remember that `issue ";"` alone does **not** block S/MIME issuance.
2. Add `0 issuemail ";"` on domains that never issue S/MIME certificates, or pin exact CA issuer-domain-names if S/MIME is used.
3. Verify RFC 8659 tree-climbing behavior across CNAME aliases and delegated mail subdomains.

## 6. Primary References

- C. Bonnell, _Certification Authority Authorization (CAA) Processing for Email Addresses_, RFC 9495, October 2023: <https://www.rfc-editor.org/info/rfc9495/>
- P. Hallam-Baker, R. Stradling, J. Hoffman-Andrews, _DNS Certification Authority Authorization (CAA) Resource Record_, RFC 8659, November 2019: <https://www.rfc-editor.org/info/rfc8659/>
