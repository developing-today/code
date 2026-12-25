# Research Supplement: RFC 7901 -- CHAIN Query Requests in DNS

- **Batch**: `21513-b442` (`code-producer-seat`)
- **Cells**: `E586-E588` (Track E -- DNS & DNSSEC Protocol Specifications)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [RFC 7901: CHAIN Query Requests in DNS](https://www.rfc-editor.org/info/rfc7901/) (P. Wouters, IETF OPS Area / DNSOP WG, Experimental, June 2016; DOI `10.17487/RFC7901`)

## 1. Problem Statement and Motivation

When a host runs a local validating (security-aware) forwarding resolver, receiving only the final DNS answer from an upstream recursive resolver is insufficient for DNSSEC validation: the client must also fetch the supporting `DNSKEY`, `DS`, `RRSIG`, and `NSEC`/`NSEC3` records up to a known trust point. RFC 7901 defines an **EDNS0 `CHAIN` option** (RFC 6891) allowing a forwarding resolver to ask an upstream recursive resolver to bundle the missing DNSSEC validation chain down to a specified closest trust point in a single response, cutting round-trip latency and upstream query volume.

## 2. Normative Protocol Rules

- **Intended Scope**: Sent only from forwarding resolvers to recursive resolvers; **authoritative servers MUST ignore** the `CHAIN` option.
- **DNSSEC Bit Requirements**:
  - Any query carrying the `CHAIN` option **MUST** have the `DO` (DNSSEC OK) bit set.
  - If `DO` is not set, or if `CD` (Checking Disabled) is set, the receiving server **MUST ignore** the `CHAIN` option.
- **Fallback & Refusal Behavior**:
  - Because constructing `CHAIN` answers requires extra CPU and bandwidth, a recursive resolver may fall back to standard DNS answers at any time.
  - If a recursive resolver refuses a `CHAIN` request (for example, over an unverified UDP transport), it **MUST respond with a zero-length `CHAIN` option** to signal `CHAIN` support over a proper transport, and **MUST NOT** return `RCODE=REFUSED`.
- **Client Validation Loop**: The forwarding resolver must never admit unvalidated records into its cache; it validates records from the Authority and Answer sections iteratively, discards any entries that cannot be validated, and returns a regular DNS answer (without a `CHAIN` option) to the local application.

## 3. Security and Privacy Considerations

- **Amplification Prevention**: Servers returning `CHAIN` payloads should verify that the peer's source IP address is not spoofed (e.g., via TCP or UDP DNS Cookies per RFC 7873) before emitting large bundled validation chains.
- **Cache Fingerprinting**: Because the `CHAIN` option encodes the client's closest known trust point, it leaks partial cache state that could fingerprint clients across network transitions. Privacy-sensitive clients may pair `CHAIN` queries with encrypted DNS transports (e.g., DNS-over-TLS per RFC 7858) or a VPN/IPsec tunnel.

## 4. Verification & Design Takeaways for Spec-Gen

- EDNS0 option decoders should enforce `DO=1` and `CD=0` preconditions before invoking chain-assembly logic and treat zero-length `CHAIN` options in responses as a transport-upgrade signal rather than a hard failure.
- Validator test suites should verify that unvalidated auxiliary records in `CHAIN` responses are strictly discarded and never leak into local caches or downstream stub responses.
