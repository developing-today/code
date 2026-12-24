# Research Supplement: RFC 9606 -- DNS Resolver Information

- **Batch**: `21513-b402` (Track E, cells `E532-E534`)
- **Primary Source**: T. Reddy.K and M. Boucadair, "DNS Resolver Information," RFC 9606, Proposed Standard, June 2024: <https://www.rfc-editor.org/info/rfc9606/>

## 1. The `RESINFO` RR Type and Authority Requirements

RFC 9606 defines the `RESINFO` DNS resource record type so DNS resolvers can publish structured metadata about their capabilities, privacy, and transparency policies for machine clients (such as clients that discover an Authentication Domain Name via DNR).

- **Wire Format**: `RESINFO` RDATA uses the same key-value format and size-limit conventions as DNS TXT records (RFC 1035 Section 3.3.14 and RFC 6763 Section 6.1).
- **Mandatory Authority Check**: A DNS client MUST discard a `RESINFO` response if the `AA` (Authoritative Answer) flag is `0`. Anycast or clustered resolvers sharing an ADN SHOULD expose consistent `RESINFO` records.

## 2. Keys, Diagnostic URLs, and Anti-Forgery Controls

- **Extended DNS Error Advertisement (`exterr`)**: Lists individual RFC 8914 Extended DNS Error (EDE) codes or code ranges that the resolver may return.
- **Diagnostic URL Constraints**: Optional resolver information URLs MUST use the `https` scheme (non-`https` URLs MUST be ignored), servers MUST serve only `text/html`, and clients MUST treat the URL strictly as IT diagnostic metadata rather than end-user UI content.
- **Authenticity**: To prevent forged resolver metadata, clients MUST either query over an authenticated encrypted transport (DoH/DoT/DoQ) or perform local DNSSEC validation (RFC 9499 Section 10).

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9606 URL resolves.
