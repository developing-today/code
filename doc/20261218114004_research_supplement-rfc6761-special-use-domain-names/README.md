# Research Supplement: RFC 6761 Special-Use Domain Names

- **Batch**: `21513-b345` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E457`-`E459`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Cheshire and M. Krochmal, _Special-Use Domain Names_, RFC 6761, February 2013 -- https://www.rfc-editor.org/rfc/rfc6761

## 1. Registry Purpose and the Seven-Actor Behavioral Taxonomy (E457)

RFC 6761 updates RFC 2606 and establishes the IANA **Special-Use Domain Names** registry for domain names that require non-standard handling by DNS software, libraries, or operators. Rather than issuing a blanket "do not query" rule, Section 5 requires every registration to answer **seven distinct behavioral questions**:

1. **Users**: Are human users free to recognize the name as special and use it with special assumptions?
2. **Application Software**: Should applications recognize the name as special and handle it differently from ordinary domain names?
3. **Name Resolution APIs and Libraries**: Should stub resolvers / OS libraries (`getaddrinfo`, etc.) intercept or synthesize responses instead of querying DNS?
4. **Caching DNS Servers**: Should recursive/caching resolvers recognize the name as special (e.g., synthesize `NXDOMAIN` locally rather than forwarding to the root)?
5. **Authoritative DNS Servers**: Should authoritative servers recognize the name as special (e.g., auto-serve empty/negative zones)?
6. **DNS Server Operators**: Should operators avoid configuring ordinary zones or configure specific local zones for the name?
7. **DNS Registries / Registrars**: Must registries and registrars reject registration requests for the name?

This 7-actor matrix prevents ambiguity between names that must never leak to the public root (like `invalid.` or RFC 1918 reverse zones) and names that are reserved only at the registry/documentation layer (like `example.`).

## 2. Normative Rules for Core Registered Special-Use Names (E458)

Section 6 of RFC 6761 codifies concrete requirements for five foundational classes of names:

- **Private-Use Reverse Zones (`10.in-addr.arpa.`, `16.172.in-addr.arpa.` .. `31.172.in-addr.arpa.`, `168.192.in-addr.arpa.`, Section 6.1)**:
  - Caching resolvers **SHOULD** recognize these zones as special and return negative responses locally unless explicitly configured otherwise, preventing RFC 1918 PTR leaks to the public root (AS112).
  - Applications and name resolution APIs treat them as ordinary names.
- **`test.` (Section 6.2)**:
  - Reserved for testing. Caching resolvers SHOULD NOT treat `test.` specially (allowing local test zones to resolve normally); registries/registrars MUST NOT allow registration.
- **`localhost.` and `*.localhost.` (Section 6.3)**:
  - Users and applications MAY recognize `localhost.` as loopback.
  - Name resolution APIs and libraries **SHOULD** recognize `localhost.` (and subdomains) as special and resolve them directly to loopback addresses (`127.0.0.1` / `::1`) or negative answers for other types, without sending queries over the network.
  - Caching resolvers **SHOULD** return loopback/negative responses locally and never forward `localhost.` queries to authoritative internet servers.
- **`invalid.` (Section 6.4)**:
  - Guaranteed never to exist. Applications MAY treat it as permanently invalid; name resolution APIs and caching resolvers **SHOULD** immediately return `NXDOMAIN` (negative response) without querying upstream servers.
- **`example.`, `example.com.`, `example.net.`, `example.org.` (Section 6.5)**:
  - Reserved for documentation. Applications, resolution APIs, caching resolvers, and authoritative servers treat them as **ordinary** domain names (no special interception); only registries/registrars block registration.

## 3. Operational Interactions and Spec-Gen Invariants (E459)

- **DNSSEC Validation Interaction**: When a caching resolver synthesizes local answers for `localhost.`, `invalid.`, or private `in-addr.arpa.` zones, it must treat those locally served zones as unsigned/insecure islands (or local trust anchors) so DNSSEC validation does not fail with `SERVFAIL` due to missing root-signed `DS`/`NSEC` chains.
- **Root Traffic Hygiene**: Proper RFC 6761 local handling in caching resolvers eliminates high-volume junk queries (`localhost`, `invalid`, RFC 1918 `PTR`) from reaching root and AS112 name servers.
- **Resolver & Stub-Library Test Targets**:
  1. Verify `invalid.` and `sub.invalid.` yield immediate `NXDOMAIN` locally with zero upstream network queries.
  2. Verify `localhost.` and `foo.localhost.` resolve to loopback (`127.0.0.1` / `::1`) without upstream forwarding.
  3. Verify `example.com.` is NOT short-circuited by resolver special-use logic and follows normal resolution.
  4. Verify RFC 1918 reverse zones (`10.in-addr.arpa.`, `168.192.in-addr.arpa.`, `16.172.in-addr.arpa.` through `31.172.in-addr.arpa.`) return local `NXDOMAIN` by default unless overridden by explicit operator zone config.
- **Primary Source**: S. Cheshire and M. Krochmal, _Special-Use Domain Names_, RFC 6761, February 2013 -- https://www.rfc-editor.org/rfc/rfc6761
