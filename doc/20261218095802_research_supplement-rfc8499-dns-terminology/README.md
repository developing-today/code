# Research Supplement: RFC 8499 (BCP 219) -- DNS Terminology

- Track / Cells: Track E (E451-E453)
- Batch: 21513-b341 (`offset-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [RFC 8499: DNS Terminology (BCP 219)](https://www.rfc-editor.org/info/rfc8499/)

## Document Role and Lineage

Published in January 2019 by P. Hoffman, A. Sullivan, and K. Fujiwara as **BCP 219**, RFC 8499 consolidates canonical DNS definitions across dozens of base and extension RFCs. It obsoletes RFC 7719 and updates RFC 2308 (and was later succeeded in BCP 219 by [RFC 9499](https://www.rfc-editor.org/info/rfc9499/)).

## Core Naming and Scope Distinctions

- **Naming system vs. DNS**: A naming system associates names with data; protocol-specific namespaces such as mDNS are explicitly outside the global DNS lookup tree.
- **Locally served DNS zone**: A special case of private DNS where names are resolved via the DNS protocol in a local context (for example, RFC 6303 `IN-ADDR.ARPA` subdomains).
- **Owner name**: The domain name where a Resource Record (RR) is located (`RFC 1034`, Section 3.6).

## Messages, Transactions, and Resource Records

- **DNS message header**: Fixed 12-octet header shared identically in format between queries and responses.
- **Authoritative Answer (`AA`) bit**: Set when the first name in the Answer section matches the `QNAME` and the responding server is authoritative for that answer (`RFC 1035`, Section 4.1.1).
- **Negative response**: A response indicating either that a requested RRset does not exist (`NXDOMAIN` or `NODATA`) or that the nameserver cannot answer via its `RCODE` (detailed in RFC 2308 Sections 2 and 7).
- **OPT pseudo-RR (meta-RR)**: Used strictly to carry per-transaction EDNS control information for the question-and-answer sequence (`RFC 6891`, Section 6.1.1).
- **TTL bounds**: Unsigned integer specifying the maximum time to live of an RR, bounded between `0` and `2,147,483,647` (`2^31 - 1`).
- **Address records**: Records of type `A` or `AAAA` (most RR types are defined for class `1`, `IN`).

## Servers and Resolver Roles

- RFC 8499 standardizes terminology across systems acting as DNS clients, DNS servers, or both (historically termed name servers or nameservers), clarifying distinctions such as recursive resolvers versus iterative resolvers (referencing RFC 4697).
- Separating authoritative serving, recursive resolution, stub resolution, and caching roles avoids ambiguity when specifying protocol state machines, negative caching rules, and security boundaries.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `a2a2cd7dbc279ba991d9318d1f9cb096dccc3100`.
