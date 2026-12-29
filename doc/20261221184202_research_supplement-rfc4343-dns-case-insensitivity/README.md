# Research Supplement: RFC 4343 -- DNS Case Insensitivity Clarification

- **Batch / Cell**: `21513-b503` / Track E (`E667-E669`)
- **Primary Reference**: RFC 4343 -- Domain Name System (DNS) Case Insensitivity Clarification, D. Eastlake 3rd, January 2006 (`https://datatracker.ietf.org/doc/html/rfc4343`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Normative Scope

RFC 4343 clarifies RFC 1034 and RFC 1035 regarding how DNS labels compare octets. DNS labels are 8-bit binary strings of length 0..63 octets; RFC 4343 specifies that case insensitivity applies **strictly to US-ASCII alphabetic octets** and never to high-bit octets (`0x80..=0xFF`).

## 2. Octet Comparison Rules (Section 3)

- Two DNS labels match if and only if they have the same length and every corresponding octet is equal after mapping ASCII uppercase `0x41..=0x5A` (`'A'..'Z'`) to lowercase `0x61..=0x7A` (`'a'..'z'`), or vice versa.
- Octets outside ASCII letters -- including digits, punctuation, control bytes (`0x00..=0x1F`), and all non-ASCII octets (`0x80..=0xFF`) -- MUST be compared **exact-octet for exact-octet** without locale-dependent case folding (no Latin-1, UTF-8, or Unicode case folding).
- Implementations MUST NOT apply locale-sensitive functions such as C `strcasecmp()` under non-C locales when comparing DNS wire labels.

## 3. Original-Case Preservation and Compression (Sections 4--5)

- **Authoritative data**: DNS servers SHOULD preserve the original capitalization of owner names and RDATA domain names as entered in zone files when answering queries, even when matching a query whose QNAME used different ASCII casing.
- **Query reflection and 0x20 bit encoding**: Stub/recursive resolvers may randomize ASCII case in QNAMEs (draft-vixie-dnsext-dns0x20) to add entropy against cache poisoning; authoritative servers that preserve QNAME case in the Question section maintain compatibility with 0x20 resolvers.
- **DNS name compression**: When compressing domain names in a DNS message (RFC 1035 Section 4.1.4), a compression pointer may reference a previously occurring suffix that differs only in ASCII case, which can alter displayed casing in compressed responses unless exact-case matching is used during compression.

## 4. Interaction with DNSSEC and IDNA

- **DNSSEC canonical form (RFC 4034 Section 6.1)**: For signature generation and verification, all uppercase US-ASCII letters in owner names and canonicalized RDATA domain names are converted to lowercase, while octets `0x80..=0xFF` remain untouched.
- **IDNA (RFC 5890--5894)**: Internationalized domain names handle Unicode case folding and normalization at the application layer before converting labels to ASCII Punycode (`xn--...`). On the wire, DNS servers still apply RFC 4343 ASCII-only rules.

## 5. Practical Guidance for DNS Parsers and Resolvers

- Implement label comparison via a dedicated `eq_ignore_ascii_case` byte comparator on raw wire slices (`&[u8]`).
- Never normalize non-ASCII octets in DNS cache keys; normalize only ASCII `0x41..=0x5A` to lowercase for cache lookup while retaining original wire casing for authoritative replies and Question-section echo.
