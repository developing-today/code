# Research Supplement: Encrypted DNS, SVCB/HTTPS Discovery, and ECH Privacy (Track C: C37-C39)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track C (C37 DNS-over-HTTPS RFC 8484 and DNS-over-QUIC RFC 9250 transport privacy, C38 SVCB and HTTPS DNS records RFC 9460 for zero-RTT ALPN and HTTP/3 negotiation, C39 Encrypted Client Hello ECH and SNI privacy boundaries for federated relays)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Even when ID peer traffic and web gateways use TLS 1.3 or Noise encryption, plaintext DNS lookups and cleartext TLS Server Name Indication (SNI) headers still leak which hosts, relays, and communities a user contacts:

1. How do DNS-over-HTTPS (DoH) and DNS-over-QUIC (DoQ) compare in latency, firewall traversal, and connection-migration behavior for mobile and roaming clients?
2. How do SVCB and HTTPS DNS resource records eliminate extra round trips when advertising HTTP/3 (`h3`), custom ports, and ECH configurations?
3. What metadata does Encrypted Client Hello (ECH) actually hide, and what IP-level or traffic-analysis leaks remain outside ECH's threat model?

## 2. Primary Source Findings

### 2.1 DNS-over-HTTPS (RFC 8484) vs. DNS-over-QUIC (RFC 9250) (C37)

RFC 8484 encapsulates DNS wire-format messages inside HTTP/2 or HTTP/3 GET/POST requests (`application/dns-message`), inheriting standard HTTPS port 443 firewall traversal and HTTP caching semantics (see [RFC 8484: DNS Queries over HTTPS](https://datatracker.ietf.org/doc/html/rfc8484)).

RFC 9250 maps each DNS query onto an independent QUIC stream over UDP port 853, eliminating TCP head-of-line blocking, avoiding HTTP framing overhead, and supporting 0-RTT resumption and QUIC connection migration across Wi-Fi/cellular handoffs (see [RFC 9250: DNS over Dedicated QUIC Connections](https://datatracker.ietf.org/doc/html/rfc9250)).

- **Operational contrast**: DoQ offers lower tail latency on lossy mobile links, but UDP/853 is frequently blocked on restrictive corporate or captive-portal networks where DoH over TCP/443 (with HTTP/3 upgrade) succeeds reliably.

### 2.2 SVCB and HTTPS Resource Records (RFC 9460) (C38)

RFC 9460 defines `SVCB` (Service Binding) and its HTTP-specific alias `HTTPS` DNS records so clients learn transport endpoints, ALPN protocols (`alpn="h3,h2"`), non-default ports, IPv4/IPv6 address hints (`ipv4hint`, `ipv6hint`), and ECH public keys (`ech=...`) in a single DNS resolution step (see [RFC 9460: Service Binding and Parameter Specification via DNS](https://datatracker.ietf.org/doc/html/rfc9460)).

- **Zero-RTT protocol upgrade**: Without `HTTPS` records, a client must connect over TCP/TLS first and wait for an `Alt-Svc` header before discovering HTTP/3 support. With `HTTPS` records, the client can race QUIC/HTTP/3 on the very first flight.
- **Zone apex aliasing**: `SVCB`/`HTTPS` AliasMode solves the long-standing restriction against placing `CNAME` records at a DNS zone apex, cleanly supporting multi-CDN and federated gateway routing.

### 2.3 Encrypted Client Hello (ECH) Privacy Boundaries (C39)

TLS 1.3 encrypts server certificates, yet the initial `ClientHello` still exposes the target hostname in the SNI extension. Encrypted Client Hello (ECH) splits the handshake into a public outer `ClientHello` (addressed to a shared client-facing server such as a CDN or relay front-end) and an encrypted inner `ClientHello` carrying the real destination SNI, encrypted under the public key fetched from the `HTTPS` DNS record (see [IETF TLS ECH Specification](https://datatracker.ietf.org/doc/draft-ietf-tls-esni/) and [Cloudflare ECH Architecture Overview](https://blog.cloudflare.com/encrypted-client-hello/)).

- **Anonymity set requirement**: ECH only hides which tenant a client is visiting when many domains share the same client-facing IP address and outer SNI. A single-tenant self-hosted VPS with a unique static IP still reveals the destination via the IP packet header even with ECH enabled.
- **Dependency on encrypted DNS**: Fetching ECH keys over plaintext DNS would leak the hostname one millisecond before the TLS handshake; ECH must be paired with DoH/DoT/DoQ to close the hostname leak.

## 3. Design Implications for ID

| Layer             | Recommended Default for ID                                         | Trade-Off / Guardrail                                                              |
| :---------------- | :----------------------------------------------------------------- | :--------------------------------------------------------------------------------- |
| Recursive DNS     | Support system resolver by default, with optional DoH/DoQ fallback | Prefer DoH over port 443 as fallback when UDP/853 is filtered                      |
| Service discovery | Publish `HTTPS` / `SVCB` records for ID gateways and relays        | Include `alpn="h3,h2"` and address hints; keep TTLs conservative during migrations |
| SNI privacy       | Enable ECH on multi-tenant shared gateways/relays                  | Document clearly that single-IP self-hosted nodes still expose destination IP      |
| Failure handling  | Implement ECH retry-config recovery on stale DNS keys              | Never silently downgrade to plaintext SNI when strict privacy mode is selected     |

## 4. Open Questions and Follow-Up Hooks

- Should ID's custom peer-to-peer relay endpoints publish `_id._udp` `SVCB` records to advertise supported Noise/QUIC versions and relay hints alongside `pkarr` records?
- How should local LAN / mDNS discovery bypass encrypted upstream DNS resolvers cleanly without leaking `.local` hostnames?

## 5. Primary Sources

1. [RFC 8484: DNS Queries over HTTPS (DoH)](https://datatracker.ietf.org/doc/html/rfc8484)
2. [RFC 9250: DNS over Dedicated QUIC Connections (DoQ)](https://datatracker.ietf.org/doc/html/rfc9250)
3. [RFC 9460: Service Binding and Parameter Specification via DNS (SVCB/HTTPS)](https://datatracker.ietf.org/doc/html/rfc9460)
4. [IETF TLS Encrypted Client Hello (draft-ietf-tls-esni)](https://datatracker.ietf.org/doc/draft-ietf-tls-esni/)
5. [Cloudflare: Encrypted Client Hello Overview](https://blog.cloudflare.com/encrypted-client-hello/)
   | Layer | Recommended Default for ID | Trade-Off / Guardrail |
   | :--- | :--- | :--- |
   | Recursive DNS | Support system resolver by default, with optional DoH/DoQ fallback | Prefer DoH over port 443 as fallback when UDP/853 is filtered |
   | Service discovery | Publish `HTTPS` / `SVCB` records for ID gateways and relays | Include `alpn="h3,h2"` and address hints; keep TTLs conservative during migrations |
   | SNI privacy | Enable ECH on multi-tenant shared gateways/relays | Document clearly that single-IP self-hosted nodes still expose destination IP |
   | Failure handling | Implement ECH retry-config recovery on stale DNS keys | Never silently downgrade to plaintext SNI when strict privacy mode is selected |
