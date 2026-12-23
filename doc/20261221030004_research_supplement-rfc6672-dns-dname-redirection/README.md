# Research Supplement: RFC 6672 -- DNAME Redirection in the DNS

- **Batch**: `21513-b471` (`offset-producer-seat`, Track E, cells `E625-E627`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Rose and W. Wijngaards, _DNAME Redirection in the DNS_, RFC 6672, Standards Track (obsoletes RFC 2672), June 2012 (`https://www.rfc-editor.org/info/rfc6672/`, DOI `https://doi.org/10.17487/RFC6672`)
- **Supporting References**: RFC 1035 (DNS), RFC 2136 (DNS Dynamic Update), RFC 3597 (Unknown DNS RR Types), RFC 4033--4035 (DNSSEC)

## 1. Purpose and Wire Format (Sections 1--2)

RFC 6672 standardizes the `DNAME` DNS Resource Record (obsoleting RFC 2672 and removing the obsolete EDNS version signaling requirement). Whereas `CNAME` aliases a single owner name, `DNAME` redirects an entire **subtree** of the DNS namespace below its owner name to a corresponding target subtree (useful for classless reverse-address delegation, IDN/Punycode domain aliasing, and domain renumbering).

- **Mnemonic and Type Code**: `DNAME`, RR type code **39** (decimal), CLASS-insensitive.
- **RDATA**: A single mandatory `<target>` field containing a fully qualified domain name.
- **Compression and Canonicalization (Section 2.5)**:
  - The `DNAME` owner name may be compressed in DNS messages like any other owner name.
  - The `DNAME` RDATA `<target>` domain name **MUST NOT** be sent in compressed form (per RFC 1035 / RFC 3597) and **MUST** be downcased for DNSSEC canonicalization and validation.
- **Coexistence Constraints**:
  - An owner name may have at most **one** `DNAME` RR, and **no `CNAME` RR** may coexist at the same owner name.
  - Unlike `CNAME`, `DNAME` **does not** redirect the owner name itself (e.g., apex `SOA`, `NS`, `MX` records at the `DNAME` owner name remain authoritative and are not redirected), and no descendant records may exist below a `DNAME` owner name in the zone.

## 2. Substitution and CNAME Synthesis (Section 3)

When an authoritative server processes a query whose `QNAME` is a strict subdomain of a `DNAME` owner name:

1. The server replaces the `DNAME` owner-name suffix of `QNAME` with the `DNAME` `<target>` domain name to form the redirected name.
2. **Answer section inclusion**: The server **always** includes the matching `DNAME` RR in the Answer section whenever `DNAME` is used as a substitution instruction (or when `QNAME` equals the owner name and `QTYPE` is `DNAME`). When `QNAME` equals the owner name and `QTYPE` matches another RR type at that owner name, `DNAME` is **not** included.
3. **CNAME synthesis**: For backward compatibility with resolvers that do not understand `DNAME`, the server synthesizes a `CNAME` RR mapping `QNAME` to the substituted target name (with TTL equal to the `DNAME` TTL, or 0 if not cacheable) and places it immediately after the `DNAME` RR in the Answer section.
4. **Length overflow**: If substituting `<target>` produces a domain name exceeding the 255-octet DNS limit, the server returns `YXDOMAIN` (RCODE 6).
5. **Wildcard DNAMEs**: Wildcarded `DNAME` records lead to non-deterministic DNSSEC validation; servers may warn, refuse to load the zone, or reject dynamic updates creating them.

## 3. Dynamic Updates and DNSSEC Validation (Sections 3.4 & 5.3)

- **Dynamic Update (RFC 2136)**: If a dynamic update attempts to add a `CNAME` at an owner name that already holds a `DNAME`, the `CNAME` addition **MUST** be ignored (mirroring RFC 2136 `CNAME` conflict rules).
- **DNSSEC validation (Section 5.3)**:
  - Synthesized `CNAME` records are **not signed online** and carry no `RRSIG`. A validating resolver **MUST NOT** trust the synthesized `CNAME` directly.
  - Instead, the validator verifies the `RRSIG` covering the `DNAME` RR itself, independently validates or re-derives the substitution from the signed `DNAME`, and recursively resolves and validates the substituted target name. Only when every link in the chain validates as secure may the `AD` (Authentic Data) bit be set.

## 4. Relevance to Specification and Resolver Testing

For DNS parser/resolver spec-generation (`developing-today/code`):

- Enforce uncompressed wire encoding of `DNAME` RDATA `<target>` (type 39) and DNSSEC downcasing.
- Test strict subdomain redirection vs. non-redirection of the `DNAME` owner name itself (`MX`/`NS`/`SOA` at owner name).
- Test `YXDOMAIN` on >255-octet synthesized targets and DNSSEC rejection of forged synthesized `CNAME` targets that disagree with the signed `DNAME`.
