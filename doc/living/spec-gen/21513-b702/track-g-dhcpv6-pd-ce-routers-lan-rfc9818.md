# Track G (G928-G930): DHCPv6 Prefix Delegation on IPv6 CE Routers in LANs (RFC 9818)

- **Batch**: `21513-b702`
- **Track / Cells**: Track G (`G928-G930`)
- **Primary Source**: [RFC 9818](https://www.rfc-editor.org/info/rfc9818/) -- _DHCPv6 Prefix Delegation on IPv6 Customer Edge (CE) Routers in LANs_ (Informational, July 2025, IETF V6OPS Working Group; T. Winters; DOI `10.17487/RFC9818`)
- **Updates**: [RFC 7084](https://www.rfc-editor.org/info/rfc7084/) (_Basic Requirements for IPv6 Customer Edge Routers_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Delegation Model

Service providers commonly delegate IPv6 address blocks shorter than `/64` (per BCP 157 / RFC 6177) to Customer Edge (CE) routers. Under original RFC 7084, CE routers provisioned LAN hosts but were not required to sub-delegate remaining prefixes to downstream LAN routers. Without DHCPv6 Identity Association for Prefix Delegation (`IA_PD`, RFC 8415 Section 21.21) on LAN interfaces, stub networks (such as those targeted by the IETF SNAC Working Group) cannot obtain routable IPv6 prefixes (RFC 9818 Section 1).

RFC 9818 selects a **flat prefix delegation** model as the zero-configuration default -- provisioning `/64` prefixes to downstream router requests -- rather than hierarchical prefix delegation, which can form unbalanced prefix trees and exhaust address space when no dynamic routing protocol is active. Multi-prefix multi-provider networks are explicitly out of scope (Section 1).

## 2. Normative LAN Prefix Delegation Requirements (LPD-1 through LPD-10)

RFC 9818 Section 5.1 adds ten requirements to RFC 7084 Section 4.3:

| ID       | Requirement Summary                                                                                                                                                                                                                                           | Normative Level / Update        |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------- |
| `LPD-1`  | Support IPv6 prefix assignment via `IA_PD` (RFC 8415 Section 13.3) on LAN interface(s)                                                                                                                                                                        | MUST                            |
| `LPD-2`  | Assign a prefix from the WAN-delegated prefix per RFC 7084 `L-2`; log system management error if insufficient prefixes remain                                                                                                                                 | MUST                            |
| `LPD-3`  | Keep the prefix assigned to a link unchanged absent local policy or topology change                                                                                                                                                                           | MUST NOT change                 |
| `LPD-4`  | Retain remaining unallocated prefixes after LAN link assignments for delegation to other routers via PD                                                                                                                                                       | MUST                            |
| `LPD-5`  | Maintain a dynamic local routing table with active PD leases and next hops; forward packets to delegated prefixes regardless of ingress interface (absent explicit filtering); remove route and return prefix to pool on release or valid-lifetime expiration | MUST                            |
| `LPD-6`  | Default filtering allows forwarding outer IPv6 packets with source addresses in delegated prefixes plus reciprocal flow packets per RFC 6092; continue dropping unassigned/undelegated traffic                                                                | MUST (updates RFC 7084 `WPD-5`) |
| `LPD-7`  | Provision `IA_PD` prefixes with prefix-length `/64` by default (for SLAAC RFC 4862 compatibility); shorter lengths may be configured for hierarchical PD                                                                                                      | MUST (default `/64`)            |
| `LPD-8`  | When configured to generate a ULA prefix (RFC 7084 `ULA-1`), continue provisioning available GUA prefixes                                                                                                                                                     | MUST                            |
| `LPD-9`  | When provisioning both ULA and GUA via PD, place GUA first in DHCPv6 packets                                                                                                                                                                                  | SHOULD                          |
| `LPD-10` | Never delegate LAN prefixes with lifetimes exceeding the remaining lifetimes of the corresponding WAN-learned prefixes                                                                                                                                        | MUST NOT                        |

## 3. Security and Operational Notes

- **Security baseline**: RFC 9818 introduces no new IANA actions (Section 7) and inherits security requirements from RFC 8213 Section 4 (server/relay message security), RFC 8415 Section 22 (DHCPv6 security), and RFC 6092 Section 6 (CPE simple security filtering) (Section 6).
- **WPD-5 update impact**: Updating RFC 7084 `WPD-5` via `LPD-6` closes a common residential/SOHO failure mode where a CE router delegates a `/64` to a downstream stub router but drops outbound or reciprocal traffic because its WAN egress/ingress filter only permits the CE router's own LAN prefix.

## 4. Verification Invariants for `developing-today/code`

For IPv6 local-network, homelab cluster, and edge-node networking in `developing-today/code` (`fleet`, `id`, `launchpad`):

1. **Lease-coupled route lifecycle (`LPD-5`)**: Verify that installing a downstream prefix lease atomically inserts the next-hop route and that lease release or valid-lifetime expiry removes the route and returns the prefix to the available pool without leaking routes.
2. **Lifetime clamping (`LPD-10`)**: Assert `lan_valid_lifetime <= wan_remaining_valid_lifetime` and `lan_preferred_lifetime <= wan_remaining_preferred_lifetime` on every PD reply and renewal.
3. **GUA-first ordering under ULA+GUA (`LPD-8`, `LPD-9`)**: Confirm that enabling ULA generation never suppresses GUA delegation and that GUA options precede ULA options in serialized DHCPv6 replies.
4. **Delegated-prefix firewall reciprocity (`LPD-6`)**: Test that default filters accept packets sourced from delegated downstream prefixes and their return flows while continuing to drop traffic for unallocated prefixes.
