# RFC 9461: Service Binding Mapping for DNS Servers (`SVCB` and `dohpath`)

- **Track / Cells**: Track E (`E352`-`E354`)
- **Batch**: `21513-b267`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

RFC 9461 (_Service Binding Mapping for DNS Servers_, Standards Track, November 2023) defines the `SVCB` resource record (RFC 9460) mapping for the `"dns"` service scheme. It allows named DNS servers -- whether recursive resolvers or authoritative servers -- to advertise alternative endpoints and encrypted transport protocols including DNS over TLS (DoT, RFC 7858), DNS over HTTPS (DoH, RFC 8484), and DNS over QUIC (DoQ, RFC 9250).

RFC 9461 serves as the general-purpose baseline mapping that higher-level discovery mechanisms such as Discovery of Designated Resolvers (DDR, RFC 9462) build upon.

## Port Prefix Naming and Identity Separation

Under RFC 9461, `SVCB` query names (QNAMEs) are constructed using Port Prefix Naming (RFC 9460 Section 2.3) with the `"dns"` scheme:

- **Default Port (53)**: For a DNS server identified as `dns1.example.com`, clients query `SVCB` records at `_dns.dns1.example.com`.
- **Non-Default Port**: When a DNS service is identified by both a hostname and a non-default port number (for example, `dns1.example.com:9953` via a DNS URI), Port Prefix Naming prepends the port label: `_9953._dns.dns1.example.com`. This preserves distinct service bindings when two DNS instances share a hostname on different ports.
- **Binding Authority vs. Authentication Name**: RFC 9461 explicitly separates the **binding authority** (the service name and optional port used to form the `SVCB` QNAME) from the **authentication name** (the DNS hostname or literal IP address authenticated during the TLS/QUIC handshake). Unless a higher-level specification overrides it, the authentication name defaults to the service name from the binding authority.

## Key `SVCB` Parameters for Encrypted DNS

- **`alpn`**: Advertises supported transport protocols such as `dot`, `doq`, `h2`, or `h3`.
- **`dohpath` (`key7`)**: Registered by RFC 9461 for DoH endpoints, carrying a relative URI Template containing the required `dns` variable (for example, `dohpath="/dns-query{?dns}"`).
- **Priority and Modes**:
  - `Priority 0` (`AliasMode`) redirects to another target name for the `SVCB` lookup without altering CNAME constraints.
  - `Priority >= 1` (`ServiceMode`) specifies concrete endpoints ordered by ascending priority, optionally accompanied by `port`, `ipv4hint`, and `ipv6hint` parameters to avoid extra round trips.

## Security and Operational Considerations

- **Bootstrap Trust and TLS Verification**: Because `SVCB` records may be retrieved over unencrypted DNS, clients must authenticate the upgraded transport against the expected authentication name (or, in DDR scenarios, verify the original resolver IP address in the server certificate's Subject Alternative Name) before switching traffic.
- **DNSSEC Protection**: Signing `_dns.<host>` `SVCB` records with DNSSEC protects clients against tampering and downgrade attacks that strip encrypted transport advertisements.
- **Graceful Fallback**: Legacy clients unaware of `SVCB` records ignore them and continue using standard port-53 DNS without breakage.

## Primary Sources

- [RFC 9461: Service Binding Mapping for DNS Servers](https://www.rfc-editor.org/info/rfc9461/)
- [IETF ADD Working Group Draft: draft-ietf-add-svcb-dns](https://datatracker.ietf.org/doc/html/draft-ietf-add-svcb-dns-02)
  RFC 9461 (_Service Binding Mapping for DNS Servers_, Standards Track, November 2023) defines the `SVCB` resource record (RFC 9460) mapping for the `"dns"` service scheme. It allows named DNS servers -- whether recursive resolvers or authoritative servers -- to advertise alternative endpoints and encrypted transport protocols including DNS over TLS (DoT, RFC 7858), DNS over HTTPS (DoH, RFC 8484), and DNS over QUIC (DoQ, RFC 9250).
