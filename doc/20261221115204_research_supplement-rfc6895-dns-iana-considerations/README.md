# Research Supplement: RFC 6895 (BCP 42) -- Domain Name System (DNS) IANA Considerations

- **Track / Cells**: Track E (`E649-E651`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: D. Eastlake 3rd, _Domain Name System (DNS) IANA Considerations_, RFC 6895 / BCP 42 (Best Current Practice, DNSEXT), April 2013, <https://www.rfc-editor.org/info/rfc6895/> (DOI: `10.17487/RFC6895`)
- **Supersedes / Updates**: Obsoletes RFC 6195; updates RFC 1183, RFC 2845 (TSIG), RFC 2930 (TKEY), and RFC 3597 (Handling of Unknown DNS RR Types)

## 1. Executive Summary

RFC 6895 (BCP 42) defines the IANA parameter allocation policies and Expert Review procedures governing the core DNS protocol registries: header flags (including the reserved `Z` bit), OPCODEs, RCODEs, Resource Record Types (`RRTYPE`s), Resource Record Classes (`CLASS`es), and label types. It establishes a structured template-driven Expert Review process for allocating new Data RRTYPEs while reserving high-impact protocol code points (header flags, OPCODEs, low-range RCODEs, and Meta/QTYPEs) for Standards Action or IETF Review.

## 2. Core DNS Registry Policies

### 2.1 DNS Header Flags and Counts (Section 2)

- The standard 12-octet DNS header contains flag bits (`QR`, `AA`, `TC`, `RD`, `RA`, `Z`, `AD`, `CD`), a 4-bit `OPCODE`, a 4-bit `RCODE`, and four 16-bit section counts (`QDCOUNT`, `ANCOUNT`, `NSCOUNT`, `ARCOUNT`, reinterpreted as `ZOCOUNT`, `PRCOUNT`, `UPCOUNT`, `ARCOUNT` for DNS Update).
- Assigning a meaning to the remaining reserved `Z` bit requires **Standards Action**.
- Extended RCODEs (combining the 4-bit header RCODE with the 8-bit EDNS0 OPT extended RCODE per RFC 6891) provide a 12-bit RCODE space with distinct ranges for IETF Review, Private Use, and Reserved values.

### 2.2 RRTYPE Subcategories and Allocation (Section 3.1)

RFC 6895 partitions the 16-bit `RRTYPE` space into three functional subcategories:

1. **Data TYPEs**: Store zone data (allocated via the Appendix A template + Expert Review process for standard data types, with dedicated Private Use ranges).
2. **QTYPEs**: Permitted only in queries (e.g., `AXFR`, `IXFR`, `ANY`), not stored as zone records.
3. **Meta-TYPEs**: Represent transient per-message metadata (e.g., `OPT`, `TSIG`, `TKEY`), some of which may also appear in queries.

Key RRTYPE governance rules:

- **Appendix A Template & Expert Review**: Applicants submit a structured template explaining why existing RRTYPEs are insufficient, confirming proper interaction with DNS semantics (wildcards, `CNAME`, `DNAME`, unknown-RRTYPE transparency per RFC 3597), and proposing an optional mnemonic. IANA maintains a public archive of approved templates.
- **AFSDB Subtype Registry Closed (Section 3.1.4)**: Following RFC 5864's deprecation of AFSDB for locating AFS cell database servers, RFC 6895 formally closes the AFSDB subtype registry to new allocations.

### 2.3 RR CLASSes and Mnemonic Disjointness (Section 3.2)

- `CLASS` is a 16-bit unsigned integer; `NAME`s are scoped per `CLASS` (the same domain name can have completely different meanings across `CLASS`es).
- `IN` (Internet) is the only DNS `CLASS` in global Internet use (`CH` Chaos and `HS` Hesiod are local-use).
- **Disjoint Mnemonics**: Assigned `CLASS` mnemonics **MUST** be completely disjoint from `RRTYPE` mnemonics and must not collide with the generic `CLASS<n>` / `TYPE<n>` syntax defined in RFC 3597 Section 5 so zone-file parsers can unambiguously distinguish `CLASS` from `RRTYPE` regardless of token order.

### 2.4 Label Types and Root Label (Section 3.3)

- The zero-length `ROOT` label terminates every domain name and cannot be used for any other purpose.
- The Binary Label type (`0b01` extended label) is designated **Historic** (referencing RFC 6891).

## 3. Engineering Takeaways for `developing-today/code`

- **Zone-File Parser Disambiguation**: Because RFC 6895 guarantees `CLASS` and `RRTYPE` mnemonics are strictly disjoint and excludes `CLASS<n>` / `TYPE<n>` from new assignments, parsers can safely accept either `<TTL> <CLASS> <TYPE>` or `<CLASS> <TTL> <TYPE>` while preserving RFC 3597 opaque fallback for unknown numeric types.
- **Strict Unknown-Flag & Private-Use Hygiene**: DNS wire decoders should ignore unknown `Z`/EDNS flags per standard rather than rejecting packets, and reserve Private Use `RRTYPE`/`RCODE` ranges exclusively for internal testing rather than shipping them on the public Internet.
