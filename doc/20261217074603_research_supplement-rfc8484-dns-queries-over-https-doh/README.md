# Research Supplement: RFC 8484 -- DNS Queries over HTTPS (DoH)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b289` / `offset-producer-seat` / Track E (`E382`-`E384`)
- **Primary Source**: [RFC 8484: DNS Queries over HTTPS (DoH)](https://www.rfc-editor.org/info/rfc8484/)

## 1. Transport, Media Type, and Exchange Mapping

RFC 8484 (October 2018) specifies sending DNS queries and receiving DNS responses over HTTPS to protect DNS traffic against passive surveillance and on-path tampering:

- **Mandatory `https` Scheme and Configured Server Scope (Sections 3 and 5)**: DoH MUST be used with the `https` URI scheme, and clients MUST NOT extend DNS resolution privileges to URIs not recognized as configured DoH servers.
- **`application/dns-message` Media Type (Section 6)**: Carries a single wire-format DNS message as defined for UDP DNS in RFC 1035. URI Templates such as `https://dnsserver.example.net/dns-query{?dns}` describe DoH endpoints.
- **HTTP/2 Minimum Recommended Transport (Section 5.2)**: HTTP/2 is the minimum RECOMMENDED HTTP version so each DNS request-response pair maps cleanly to one HTTP exchange with multi-stream concurrency and out-of-order response delivery (matching classic UDP DNS semantics).
- **DNS vs. HTTP Error Handling (Section 4.2.1)**: HTTP status codes report HTTP-layer transport/processing outcomes, while DNS response codes inside `application/dns-message` report DNS-layer query success or failure.

## 2. Caching, Privacy, and Security Considerations

- **Cache Interaction and DNS ID Normalization (Sections 4 and 5.1)**: Because a DoH exchange may traverse both HTTP and DNS caches, varying the DNS message ID across semantically equivalent queries fragments HTTP caching (clients typically fix the DNS ID to `0` for cacheable GET requests).
- **On-the-Wire Protection vs. HTTP Correlation (Sections 8.1 and 8.2)**: HTTPS encrypts DNS payloads and authenticates the DoH server, mitigating passive eavesdropping and rogue-server diversion. However, HTTPS introduces new server-side correlation vectors -- including stateful HTTP session tokens and implicit fingerprinting from the unique set and ordering of HTTP request header fields.
- **DNSSEC Still Required for Data Integrity**: Transport encryption authenticates the DoH server but does not guarantee response authenticity if the DoH server itself is compromised; end-to-end DNSSEC validation remains necessary.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the RFC Editor URL resolves and matches the RFC 8484 sections cited above.

## Follow-up

- [SPEC.md](SPEC.md) -- DoH endpoint pinning + DNS ID normalization spec (#27191).
