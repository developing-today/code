# RFC 9602: Segment Routing over IPv6 (SRv6) Segment Identifiers in the IPv6 Addressing Architecture

## Document Metadata

| Field                | Value                                                                                    |
| -------------------- | ---------------------------------------------------------------------------------------- |
| RFC Number           | RFC 9602                                                                                 |
| Title                | Segment Routing over IPv6 (SRv6) Segment Identifiers in the IPv6 Addressing Architecture |
| Category             | Informational                                                                            |
| Published            | October 2024                                                                             |
| Author               | S. Krishnan (Cisco)                                                                      |
| Working Group / Area | IPv6 Maintenance (6MAN) / Internet Area (INT)                                            |
| Stream               | IETF                                                                                     |
| DOI                  | 10.17487/RFC9602                                                                         |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9602/                                                 |

## 1. Overview and Scope

RFC 9602 examines how Segment Routing over IPv6 (SRv6) Segment Identifiers (SIDs) relate to the IPv6 Addressing Architecture (RFC 4291) and allocates a dedicated special-purpose IPv6 `/16` prefix (`5f00::/16`) specifically for SRv6 SIDs.

In SRv6 (RFC 8754), SR source nodes place a 128-bit SID into the IPv6 Destination Address field, and SR segment endpoint nodes execute local instructions bound to that SID. While SIDs appear in IPv6 Destination Address fields, SRv6 SIDs are not assigned to end-host interfaces and exhibit forwarding and encoding semantics that differ from RFC 4291 unicast interface addresses.

## 2. SRv6 SIDs and the IPv6 Addressing Architecture

- **SRH Segment List distinction**: Not every 128-bit entry in an SRH Segment List (RFC 8754) is an SRv6 SID. Entries representing ordinary local interfaces ("A FIB entry that represents a local interface, not locally instantiated as an SRv6 SID", RFC 8754 Section 4.3) remain standard IPv6 addresses that must conform to RFC 4291. RFC 9602 applies solely to SRv6 SIDs not assigned to local interfaces.
- **`LOC:FUNCT:ARG` structure**: Per RFC 8986 Section 3.1, an SRv6 SID consists of an `L`-bit Locator (`LOC`), an `F`-bit Function (`FUNCT`), and an `A`-bit Argument (`ARG`), zero-padded to 128 bits if `L + F + A < 128`.
- **Transit node forwarding under BCP 198 (RFC 7608)**: SR-unaware transit nodes treat an SRv6 SID in the IPv6 Destination Address strictly as a variable-length longest-prefix-match forwarding prefix corresponding to the Locator (`LOC`), never as an end-host delivery address. BCP 198 explicitly decouples IPv6 forwarding from RFC 4291 address semantics without overriding RFC 4291 for host interfaces.
- **No subnet-router anycast conflict**: Because all SIDs within a Locator prefix reside inside the single node identified by that Locator, there is no conflict with RFC 4291 Section 2.6.1 subnet-router anycast requirements.
- **Precedent**: Non-RFC 4291 IPv6 address formats already exist in IETF specifications such as IPv4/IPv6 translators (RFC 6052) and ORCHIDv2 (RFC 7343).

## 3. Compressed SIDs (C-SIDs)

In Compressed-SID (C-SID) encodings, a single 128-bit Segment List entry acts as a container for multiple compressed SIDs. An SR-aware segment endpoint derives the next Destination Address using the `ARG` portion of the current Destination Address, without modifying the leading Locator Block. Because transit nodes within the SR Domain still forward strictly on the unchanged Locator prefix, C-SID processing introduces no data-plane changes on SR-unaware transit routers.

## 4. Dedicated SRv6 Prefix Allocation (`5f00::/16`)

To signal explicitly that SRv6 SIDs do not conform to RFC 4291 and to enable simple fail-closed edge filtering around SR Domains, RFC 9602 allocates `5f00::/16` in the IANA `IANA IPv6 Special-Purpose Address Registry`:

| Attribute            | Value                         |
| -------------------- | ----------------------------- |
| Address Block        | `5f00::/16`                   |
| Name                 | `Segment Routing (SRv6) SIDs` |
| RFC                  | RFC 9602                      |
| Allocation Date      | `2024-04`                     |
| Termination Date     | `N/A`                         |
| Source               | `True`                        |
| Destination          | `True`                        |
| Forwardable          | `True`                        |
| Globally Reachable   | `False`                       |
| Reserved-by-Protocol | `False`                       |

### DNS Guidance

Global DNS (RFC 9499) SHOULD NOT reference addresses assigned from `5f00::/16`. Operational conventions and allocation guidelines within `5f00::/16` are deferred to subsequent specifications by the SRv6 community.

## 5. Security Considerations

- **Edge filtering and fail-closed boundaries**: Using `5f00::/16` simplifies ingress and egress ACLs at SR Domain boundaries so SRv6 packets cannot enter an SR Domain from untrusted external networks (RFC 8754 Section 5.1) or leak into SR-unaware networks.
- **Non-dedicated prefix deployments**: Operators deploying SRv6 outside `5f00::/16` must maintain stricter manual ingress/egress filters across all SR Domain edges to prevent SRv6 packet leakage or injection.
- **Inherited security models**: Security considerations from Segment Routing Architecture (RFC 8402), SRH (RFC 8754), SRv6 Network Programming (RFC 8986), and IP tunneling (RFC 6169) continue to apply.

## 6. Implementation Checklist

- Treat `5f00::/16` as non-globally-reachable (`Globally Reachable: False`) and enforce ingress/egress filtering at SR Domain border routers.
- Ensure transit IPv6 forwarding tables support variable-length Locator prefixes per BCP 198 (RFC 7608) without applying RFC 4291 interface-ID assumptions to transit lookups.
- Do not publish `5f00::/16` addresses in global DNS zones.
