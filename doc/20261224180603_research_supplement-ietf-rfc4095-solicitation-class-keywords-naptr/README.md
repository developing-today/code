# Research Supplement: IETF RFC 4095 -- Attaching Meaning to Solicitation Class Keywords

- **Batch**: `21513-b643` (`code-producer-seat`)
- **Track / Cells**: Track E (`E850-E852`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - C. Malamud, _Attaching Meaning to Solicitation Class Keywords_, IETF Proposed Standard, May 2005 (DOI: `10.17487/RFC4095`): https://www.rfc-editor.org/info/rfc4095/
  - Companion SMTP extension: RFC 3865 (_A No Soliciting SMTP Service Extension_, September 2004): https://www.rfc-editor.org/info/rfc3865/

## Overview

RFC 4095 defines a DNS-based Dynamic Delegation Discovery System (DDDS, RFC 3401) application using `NAPTR` resource records to map a domain-based **Solicitation Class Keyword** (from RFC 3865's `NO-SOLICITING` SMTP extension) to a descriptive URI explaining the policy or meaning of that keyword.

## DDDS & NAPTR Resolution Rules

- **First Well Known Rule**: Replace the `:` delimiter with `.` and reverse the Solicitation Class Keyword labels to form a valid DNS domain name (for example, `com.example:adv` transforms into `adv.example.com`).
- **Database**: Standard DNS (`IN NAPTR` queries).
- **Mandatory NAPTR Record Fields**:
  - `ORDER` / `PREFERENCE`: Among records with the lowest `ORDER`, select those with the lowest `PREFERENCE`.
  - `FLAGS`: MUST contain `"U"` (terminal URI output).
  - `SERVICES`: MUST contain only `"no-solicit"` (reserved in IANA Application Service Tag Registry).
  - `REGEXP`: MUST contain a valid RFC 3986 URI (e.g., `"!!http://infinite.example.com/keywordinfo.html!"`).
  - `REPLACEMENT`: MUST be empty (`.`).

## Security Considerations

RFC 4095 explicitly warns that while RFC 3865 anchors solicitation class keywords in domain names, neither RFC 3865 nor RFC 4095 defines trust or sender authentication. A sender or intermediate MTA can insert an arbitrary solicitation class keyword to mislead recipients into following an untrusted URI; clients should treat resolved URIs as untrusted external references.

## Applicability to `developing-today/code`

When implementing DDDS/NAPTR resolvers or SMTP `NO-SOLICITING` policy tooling in `developing-today/code`, enforce the label-reversal rule, strict `"U"` / `"no-solicit"` / empty-replacement NAPTR validation, and untrusted-URI handling per RFC 4095.
