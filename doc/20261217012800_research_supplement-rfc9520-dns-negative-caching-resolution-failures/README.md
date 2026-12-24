# Research Supplement: RFC 9520 -- Negative Caching of DNS Resolution Failures

- **Batch**: `21513-b276`
- **Track / Cells**: Track E (`E364`-`E366`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Standards Updates and Scope

RFC 9520 (December 2023, Proposed Standard; D. Wessels, W. Carroll, and M. Thomas, IETF DNSOP Working Group) hardens recursive DNS resolvers against retry storms caused by broken delegations, lame nameservers, and DNSSEC validation failures.

It formally updates three prior DNS specifications:

- **RFC 2308**: Upgrades caching of TYPE 3 negative responses (resolution failures such as `SERVFAIL`) from optional to **mandatory**.
- **RFC 4035**: Upgrades caching of DNSSEC validation failures from optional to **mandatory**.
- **RFC 4697**: Expands the prohibition against aggressive requerying of `NS` records at a failing zone's parent zone.

## 2. Normative Caching Bounds and Backoff Rules (Section 3.2)

| Requirement                | Normative Rule                                                                                                                                                                                         |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Failure Cache Existence    | Resolvers **MUST** implement a cache for resolution failures; when an incoming query matches a cached failure, the resolver **MUST NOT** send outgoing upstream queries until the cache entry expires. |
| Minimum TTL                | Resolvers **MUST** cache resolution failures for at least **1 second** (operator-configurable minimum **SHOULD** be supported).                                                                        |
| Maximum TTL                | Consistent with RFC 2308, resolution failures **MUST NOT** be cached for longer than **5 minutes** (300 seconds).                                                                                      |
| Persistent Failure Backoff | Resolvers **SHOULD** apply linear or exponential backoff for recurring failures (for example, starting at 5 seconds and increasing on repeated failed retries up to the 5-minute cap).                 |
| Memory / CPU Protection    | Resolvers **SHOULD** bound memory and processing resources devoted to the failed-resolution cache to mitigate resource-exhaustion attacks.                                                             |

## 3. Interaction with Extended DNS Errors (RFC 8914)

While Extended DNS Errors (EDE, RFC 8914) attach diagnostic codes to `SERVFAIL` responses, RFC 9520 operates strictly at the resolution-failure layer and does not alter RCODE processing semantics. Resolvers may apply distinct cache durations within the `[1s, 300s]` window for different failure classes while still enforcing the mandatory floor and ceiling.

## 4. Operational Guidance

- Tuning the minimum failure TTL trades faster recovery from transient upstream blips against lower retry amplification during prolonged authoritative outages.
- Always cap failed-resolution cache memory independently from positive caches so NXDOMAIN/SERVFAIL floods cannot evict healthy records or exhaust resolver RAM.

## 5. Primary Sources

- [RFC 9520: Negative Caching of DNS Resolution Failures](https://www.rfc-editor.org/info/rfc9520/)
- [IETF DNSOP Working Group Documents](https://datatracker.ietf.org/wg/dnsop/)
