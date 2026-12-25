# RFC 9462: Discovery of Designated Resolvers (DDR) via `_dns.resolver.arpa` SVCB Records

- **Track / Matrix Cells**: Track E (`E349`-`E351`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b264` (`code-producer-seat`)
- **Primary Sources**:
  - T. Pauly, E. Kinnear, C. A. Wood, P. McManus, T. Jensen, "Discovery of Designated Resolvers", RFC 9462, November 2023 (Standards Track): https://www.rfc-editor.org/info/rfc9462/
  - APNIC Blog, "Discovering the Discovery of Designated Resolvers" (2025 empirical measurement study): https://blog.apnic.net/2025/09/02/discovering-the-discovery-of-designated-resolvers/
  - IETF Datatracker (`draft-ietf-add-ddr-10`): https://datatracker.ietf.org/doc/html/draft-ietf-add-ddr-10

## 1. Purpose and Scope of DDR

Clients provisioned with a legacy unencrypted DNS resolver IP address (via DHCPv4, DHCPv6, IPv6 RDNSS, or static configuration) historically had no standardized, in-band way to discover whether that same operator offers **DNS-over-HTTPS (DoH)**, **DNS-over-TLS (DoT)**, or **DNS-over-QUIC (DoQ)**, along with non-default ports or DoH URI templates (`dohpath`).

`RFC 9462` defines **Discovery of Designated Resolvers (DDR)** using DNS `SVCB` records (`RRType 64`, `RFC 9460`) and the special-use domain name **`_dns.resolver.arpa`**. DDR is strictly scoped to upgrading a client from an existing resolver to a **Designated Resolver** operated by the same entity (or cooperating entities), never to overriding the user's resolver choice with an unrelated third party.

## 2. Two Discovery Modes

### Mode A: Bootstrapping from an Unencrypted Resolver IP (Section 4)

1. The client sends a DNS query for `_dns.resolver.arpa` of type `SVCB` (64) directly to the configured unencrypted resolver IP.
2. If the resolver has no Designated Resolver, it SHOULD respond with `NODATA` (providing an explicit negative signal rather than `NXDOMAIN` or timeout).
3. If supported, the resolver returns one or more `SVCB` records containing `alpn` (e.g., `h2`, `h3`, `dot`, `doq`), `port`, `ipv4hint`/`ipv6hint`, and `dohpath` (`key7`, e.g., `/dns-query{?dns}`), ordered by `SvcPriority`.

### Mode B: Discovery from a Known Resolver Name (Section 5)

When the client already knows an Encrypted DNS Resolver's hostname (for example, via user configuration or DHCP/RA **Discovery of Network-designated Resolvers / DNR**, `RFC 9463`), it queries `_dns.<resolver-name>` for `SVCB` records via any available resolver to discover alternative encrypted transports (such as falling back from blocked DoT port 853 to DoH port 443).

## 3. Verified vs. Opportunistic Discovery (Anti-Hijacking Guarantees)

Because the initial `_dns.resolver.arpa` query travels over unencrypted UDP/TCP, an on-path attacker could forge a fake `SVCB` response pointing to an attacker-controlled DoH server. `RFC 9462` prevents silent hijacking via strict TLS validation:

| Mode                                      | Condition                                                                                         | Mandatory Client Verification                                                                                                                                                                                                                        |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Verified Discovery** (Section 4.2)      | Publicly routable unencrypted resolver IP                                                         | The Designated Resolver's TLS certificate MUST chain to a trusted root AND MUST contain the **original unencrypted resolver's IP address** in its `subjectAltName` (iPAddress SAN) extension, proving the same operator controls the designating IP. |
| **Opportunistic Discovery** (Section 4.3) | Private/local resolver IP (e.g., RFC 1918 home router) where public IP-SAN certs cannot be issued | Client may connect opportunistically without IP-SAN verification, but MUST isolate the discovered configuration to that specific network and never treat it as authenticated.                                                                        |
| **Known-Name Discovery** (Section 5)      | Client knows resolver hostname `R`                                                                | The Designated Resolver's TLS certificate MUST contain the **original known hostname `R`** in `subjectAltName` (dNSName), even if the `SVCB` `TargetName` points to a different host (e.g., `doh.example.com`).                                      |

## 4. Operational Constraints and Empirical Deployment Notes

1. **Per-Network Scoping**: Designations are strictly per-resolver and per-network. If a client connects to a different network that happens to assign the same private IP (e.g., `192.168.1.1`), it SHOULD NOT reuse a cached Designated Resolver without re-running DDR on the new network.
2. **Real-World Adoption**: An April 2025 APNIC measurement of 676.4k DDR records observed DoT, DoH (`h2`/`h3`), and DoQ advertised across 171 distinct ports (dominated by 443 and 853), with `/dns-query{?dns}` as the most common `dohpath` value and the top five public DNS operators accounting for 97.4% of designated public resolvers.
3. **Middlebox Interference**: Stub resolvers implementing DDR must handle broken forwarders that strip `SVCB` records, return `FORMERR`/`NOTIMP`, or forward `_dns.resolver.arpa` upstream to a public resolver whose IP does not match the local forwarder's IP (which Verified Discovery safely rejects due to IP-SAN mismatch).
   | Mode | Condition | Mandatory Client Verification |
   | --- | --- | --- |
   | **Verified Discovery** (Section 4.2) | Publicly routable unencrypted resolver IP | The Designated Resolver's TLS certificate MUST chain to a trusted root AND MUST contain the **original unencrypted resolver's IP address** in its `subjectAltName` (iPAddress SAN) extension, proving the same operator controls the designating IP. |
   | **Opportunistic Discovery** (Section 4.3) | Private/local resolver IP (e.g., RFC 1918 home router) where public IP-SAN certs cannot be issued | Client may connect opportunistically without IP-SAN verification, but MUST isolate the discovered configuration to that specific network and never treat it as authenticated. |
   | **Known-Name Discovery** (Section 5) | Client knows resolver hostname `R` | The Designated Resolver's TLS certificate MUST contain the **original known hostname `R`** in `subjectAltName` (dNSName), even if the `SVCB` `TargetName` points to a different host (e.g., `doh.example.com`). |
