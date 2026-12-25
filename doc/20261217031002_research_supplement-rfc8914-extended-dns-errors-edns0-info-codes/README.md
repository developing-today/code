# Research Supplement: RFC 8914 -- Extended DNS Errors (EDE)

- **Batch**: `21513-b280` (`Track E`, cells `E370`-`E372`)
- **Primary Source**: IETF RFC 8914, _Extended DNS Errors_, October 2020 (`https://www.rfc-editor.org/info/rfc8914/`)
- **Scope**: Additive, docs-only DNS protocol reference covering EDNS(0) Option Code 15 wire layout, DNSSEC and policy-filtering `INFO-CODE` categories, multi-option handling, and security/trust boundaries.

## 1. Wire Format and RCODE Orthogonality

RFC 8914 defines the Extended DNS Error (EDE) EDNS(0) option (`OPTION-CODE = 15`) carried inside the OPT pseudo-RR (RFC 6891). It may appear in any DNS response (`SERVFAIL`, `NXDOMAIN`, `REFUSED`, or even `NOERROR`) when the query included an OPT pseudo-RR.

Each EDE option carries:

- **`INFO-CODE` (16-bit unsigned integer)**: Indexes the IANA Extended DNS Error Codes registry.
- **`EXTRA-TEXT` (optional UTF-8 string)**: Human-readable diagnostic context (recommended especially for `INFO-CODE = 0`, Other).

Senders MAY attach multiple EDE options in a single DNS message, and receivers MUST accept messages containing multiple EDE options (even if they ignore them). Crucially, EDE is strictly diagnostic: applications MUST continue processing the DNS header `RCODE` according to existing specifications regardless of any EDE values present.

## 2. Key Defined `INFO-CODE` Categories

| Code Range / Values         | Category                       | Representative Meanings                                                                                                                                                                                                              |
| :-------------------------- | :----------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`                         | Other                          | Uncategorized error; implementations SHOULD include `EXTRA-TEXT`.                                                                                                                                                                    |
| `1`, `2`, `5`-`11`          | DNSSEC validation failures     | `1` Unsupported DNSKEY Algorithm, `2` Unsupported DS Digest Type, `5` DNSSEC Indeterminate, `6` DNSSEC Bogus, `7` Signature Expired, `8` Signature Not Yet Valid, `9` DNSKEY Missing, `10` RRSIGs Missing, `11` No Zone Key Bit Set. |
| `3`                         | Stale cache fallback           | `3` Stale Answer returned when upstream resolution timed out and cached data was served instead of an error.                                                                                                                         |
| `4`, `15`, `16`, `17`, `18` | Policy & filtering attribution | `4` Forged Answer (answer still provided), `15` Blocked (resolver operator policy), `16` Censored (external legal/regulatory mandate), `17` Filtered (client-requested filter), `18` Prohibited.                                     |

## 3. Security and Privacy Considerations

- **Unauthenticated over cleartext DNS**: EDE options are not covered by DNSSEC signatures; over unencrypted UDP/TCP DNS, an on-path attacker can inject, alter, or strip EDE options. Clients should treat EDE as trustworthy only over authenticated encrypted transports (DoT, DoH, DoQ) to a trusted resolver.
- **Information leakage**: Returning specific codes such as `18` (Prohibited) or descriptive `EXTRA-TEXT` can reveal internal policy state, blocklist membership, or upstream topology; operators should scope EDE verbosity to authorized client populations.

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It summarizes RFC 8914 wire semantics and diagnostic codepoints for DNS resolver/client tooling without modifying repository code or claiming compiled verification.

- **Primary Source**: IETF RFC 8914, _Extended DNS Errors_, October 2020 (`https://www.rfc-editor.org/info/rfc8914/`)
  | Code Range / Values | Category | Representative Meanings |
  | :--- | :--- | :--- |
  | `0` | Other | Uncategorized error; implementations SHOULD include `EXTRA-TEXT`. |
  | `1`, `2`, `5`-`11` | DNSSEC validation failures | `1` Unsupported DNSKEY Algorithm, `2` Unsupported DS Digest Type, `5` DNSSEC Indeterminate, `6` DNSSEC Bogus, `7` Signature Expired, `8` Signature Not Yet Valid, `9` DNSKEY Missing, `10` RRSIGs Missing, `11` No Zone Key Bit Set. |
  | `3` | Stale cache fallback | `3` Stale Answer returned when upstream resolution timed out and cached data was served instead of an error. |
  | `4`, `15`, `16`, `17`, `18` | Policy & filtering attribution | `4` Forged Answer (answer still provided), `15` Blocked (resolver operator policy), `16` Censored (external legal/regulatory mandate), `17` Filtered (client-requested filter), `18` Prohibited. |
