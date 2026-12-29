# RFC 9463: DHCP and Router Advertisement Options for Discovery of Network-designated Resolvers (DNR)

- **Track / Cells**: Track E (`E355`-`E357`)
- **Batch**: `21513-b269`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

**RFC 9463** (_DHCP and Router Advertisement Options for the Discovery of Network-designated Resolvers (DNR)_, Proposed Standard, November 2023, M. Boucadair, T. Reddy.K, D. Wing, N. Cook, and T. Jensen) defines **DHCPv4** (RFC 2132), **DHCPv6** (RFC 8415), and **IPv6 Router Advertisement (RA)** (RFC 4861) Encrypted DNS options that allow local networks to advertise encrypted DNS resolvers -- DNS over HTTPS (DoH), DNS over TLS (DoT), and DNS over QUIC (DoQ) -- directly during host network provisioning.

DNR complements RFC 9461 (DNS `SVCB` mapping) and RFC 9462 (Discovery of Designated Resolvers, DDR).

## Bundled Option Payload and Probing Elimination

Each Encrypted DNS option conveys a single, self-contained bundle:

1. **Service Priority**: Explicit priority when multiple encrypted DNS resolver instances are advertised.
2. **Authentication Domain Name (ADN)** (mandatory): Encoded per RFC 8415 Section 10, identifying the resolver hostname authenticated during TLS/QUIC handshakes.
3. **Ordered IP Address List**: One or more resolver IP addresses (private IPv4, IPv6 Link-Local, ULA, or GUA) ordered by preference. In IPv6 RA options, all addresses in one option share a single Lifetime value (multiple options can be sent if different Lifetimes are needed).
4. **Service Parameters (`SvcParams`)**: Encoded per RFC 9460 Section 2.2 (such as `alpn`, `port`, and `dohpath`), associating each encrypted protocol directly with its IP addresses so hosts do not need to blindly probe multiple protocols or ports.

**Why a Single Bundled Option?** Carrying the ADN, IP addresses, and service parameters together in one option removes the need for a separate correlation mechanism when a network advertises multiple distinct ADNs.

## Client Validation Checks

Upon receiving a DNR Encrypted DNS option, a host must validate:

- The mandatory ADN is present and properly encoded per RFC 8415 Section 10.
- If additional data is supplied beyond ADN-only mode:
  - Service parameters conform to RFC 9460 Section 2.2.
  - At least one valid IP address is included.
  - Service parameters **must not** contain `ipv4hint` or `ipv6hint` (because the option already carries the authoritative IP address list).

In ADN-only mode (when no IP addresses or service parameters are included), the client issues `SVCB` queries (RFC 9461) to resolve endpoint parameters -- noting that plaintext Do53 queries are vulnerable to active attacks unless protected by DNSSEC.

## Interaction with DDR (RFC 9462)

Per RFC 9462 Section 6.5, when a network provides encrypted DNS configuration via DNR (DHCP or IPv6 RA), clients can suppress `resolver.arpa` DDR queries to the unencrypted DNS server learned from that network, and **DNR indications SHOULD take precedence** over DDR results for the same resolver in case of conflict.

## Primary Sources

- [RFC 9463: DHCP and Router Advertisement Options for the Discovery of Network-designated Resolvers (DNR)](https://www.rfc-editor.org/info/rfc9463/)
- [RFC 9462: Discovery of Designated Resolvers (Section 6.5 DNR Interaction)](https://www.rfc-editor.org/info/rfc9462/)
  **RFC 9463** (_DHCP and Router Advertisement Options for the Discovery of Network-designated Resolvers (DNR)_, Proposed Standard, November 2023, M. Boucadair, T. Reddy.K, D. Wing, N. Cook, and T. Jensen) defines **DHCPv4** (RFC 2132), **DHCPv6** (RFC 8415), and **IPv6 Router Advertisement (RA)** (RFC 4861) Encrypted DNS options that allow local networks to advertise encrypted DNS resolvers -- DNS over HTTPS (DoH), DNS over TLS (DoT), and DNS over QUIC (DoQ) -- directly during host network provisioning.
