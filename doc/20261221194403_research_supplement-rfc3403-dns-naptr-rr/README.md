# Research Supplement: RFC 3403 -- DNS NAPTR Resource Record (DDDS Part 3)

- **Batch / Cell**: `21513-b505` / Track E (`E670-E672`)
- **Primary Reference**: RFC 3403 -- Dynamic Delegation Discovery System (DDDS) Part Three: The Domain Name System (DNS) Database, M. Mealling, October 2002 (`https://datatracker.ietf.org/doc/html/rfc3403`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Role and Wire Format (RRTYPE 35)

The **Naming Authority Pointer (NAPTR)** resource record (`TYPE = 35`) stores DDDS rewrite rules in DNS, enabling clients to map a domain name or identifier (such as a SIP domain or E.164 telephone number in ENUM) to a service protocol, transport, URI, or SRV target.

Each NAPTR RDATA contains six fields in order:

1. **`ORDER`** (16-bit unsigned integer): Primary evaluation priority (lower values MUST be processed first; once a rule matches at a given `ORDER`, higher `ORDER` records are not tried).
2. **`PREFERENCE`** (16-bit unsigned integer): Tie-breaker among records with the same `ORDER` (lower values preferred, though clients may fall back across equal-`ORDER` records).
3. **`FLAGS`** (`<character-string>`): Controls whether the rule is terminal or requires another NAPTR lookup.
4. **`SERVICES`** (`<character-string>`): Application-specific service/protocol tags (e.g., `"SIP+D2U"`, `"SIPS+D2T"`, `"E2U+sip"`).
5. **`REGEXP`** (`<character-string>`): POSIX Extended Regular Expression substitution (`delim-pattern-delim-replacement-delim[i]`) applied to the original input string.
6. **`REPLACEMENT`** (`<domain-name>`): Next domain name to query (SRV, A/AAAA, or another NAPTR).

## 2. Mutual Exclusion and Flag Semantics

- **`REGEXP` vs `REPLACEMENT` mutual exclusion**: A valid NAPTR record MUST populate at most one of `REGEXP` or `REPLACEMENT`. When `REGEXP` is non-empty, `REPLACEMENT` MUST be the root label `.` (`0x00`); when `REPLACEMENT` is used, `REGEXP` MUST be empty (`""`).
- **Standard `FLAGS` values (RFC 3403 Section 4 / RFC 3263)**:
  - `"S"`: Terminal lookup yielding a domain name for **SRV** records (RFC 2782).
  - `"A"`: Terminal lookup yielding a domain name for **A / AAAA** address records.
  - `"U"`: Terminal lookup whose `REGEXP` output is a **URI** (e.g., `sip:alice@example.com`).
  - `"P"`: Protocol-specific continuation defined by the application.
  - `""` (empty): Non-terminal rule; client performs another NAPTR query on the output domain name.

## 3. DNS Compression and Parsing Pitfalls

- **No wire compression on `REPLACEMENT` (Section 4.1)**: Per RFC 3597 / RFC 3403, senders MUST NOT compress the `REPLACEMENT` domain name in NAPTR RDATA (unlike legacy RFC 1035 RRs) so DNSSEC canonicalization and unknown-RR intermediaries remain lossless.
- **Regex safety**: Because `REGEXP` strings come from untrusted DNS responses, resolvers MUST enforce bounded execution time / non-backtracking regex engines and validate the delimiter character (`!` is conventional, never a digit or `i`) to prevent ReDoS attacks.
