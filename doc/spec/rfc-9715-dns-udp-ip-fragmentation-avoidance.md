# RFC 9715: IP Fragmentation Avoidance in DNS over UDP

## Document Metadata

| Field                | Value                                       |
| -------------------- | ------------------------------------------- |
| RFC Number           | RFC 9715                                    |
| Title                | IP Fragmentation Avoidance in DNS over UDP  |
| Category             | Informational                               |
| Published            | January 2025                                |
| Authors              | K. Fujiwara (JPRS), P. Vixie (AWS Security) |
| Working Group / Area | DNSOP / Operations and Management (OPS)     |
| Stream               | IETF                                        |
| DOI                  | 10.17487/RFC9715                            |
| IANA Actions         | None                                        |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9715/    |

## 1. Overview and Threat Model

RFC 9715 documents operational and implementation practices to avoid IPv4 and IPv6 fragmentation in DNS over UDP. Although originally developed as a Best Current Practice, it was published as Informational due to heterogeneous operating-system socket-option semantics across platforms.

IP fragmentation weakens DNS over UDP against off-path cache poisoning and denial-of-service attacks:

- **Reduced entropy in trailing fragments**: The 16-bit UDP source port and 16-bit DNS Query ID reside exclusively in the first IP fragment. Trailing fragments rely only on the IPv4 Identification field (16 bits) or IPv6 Fragment Header Identification field (32 bits), allowing an off-path attacker to forge or overwrite trailing DNS records (such as unsigned delegation glue or RRsets) during reassembly.
- **Path MTU Discovery (PMTUD) spoofing**: Off-path attackers can inject forged ICMP Destination Unreachable / Fragmentation Needed (`NEEDFRAG`) or ICMPv6 Packet Too Big messages to force a responder to fragment UDP replies into tiny segments, expanding the poisoning window.
- **Middlebox drops**: Firewalls and NAT gateways routinely drop trailing IP fragments or IPv6 Fragment Headers, causing silent query timeouts and retry storms.

## 2. Normative-Style Recommendations (R1 through R11)

RFC 9715 organizes 11 concrete recommendations across three operational roles:

### 2.1 DNS Responders (Authoritative Servers and Recursive Resolvers)

- **R1 (No IPv6 fragmentation)**: Responders SHOULD avoid IPv6 fragmentation completely (aligning with RFC 8200 path-MTU constraints where routers do not fragment IPv6 packets).
- **R2 (Prevent IPv4 fragmentation safely)**: Responders SHOULD disable IPv4 fragmentation without enabling stateful per-destination kernel PMTUD for UDP, which is vulnerable to forged ICMP attacks. On BSD-derived stacks, setting the Don't Fragment (`DF`) flag avoids fragmentation; on Linux, kernel PMTUD for UDP (`IP_MTU_DISCOVER`) is harmful, so implementations use `IP_PMTUDISC_OMIT` (falling back to `IP_PMTUDISC_DONT` where unavailable).
- **R3 (Cap UDP response size)**: Responders SHOULD limit outgoing DNS-over-UDP payload size to the minimum of:
  1. The requestor's advertised EDNS(0) UDP payload size,
  2. The outgoing interface MTU minus IP/UDP headers,
  3. The operator-configured network path MTU limit, and
  4. A RECOMMENDED default ceiling of **1400 octets** (noting DNS Flag Day 2020's conservative default of **1232 octets** = 1280 IPv6 minimum MTU minus 40B IPv6 header minus 8B UDP header, and the RFC 4035 DNSSEC floor of **1220 octets**).
- **R4 (Truncate on `EMSGSIZE` / MTU error)**: When sending a UDP reply fails with `EMSGSIZE` (or equivalent path-MTU error), the responder SHOULD rebuild a smaller response fitting the limit or set the `TC` (Truncated) bit per RFC 1035 so the requestor retries over TCP.

### 2.2 DNS Requestors (Stub and Recursive Resolvers)

- **R5 (Conservative EDNS(0) buffer size)**: Requestors SHOULD cap their advertised EDNS(0) UDP payload size at **1400 octets** or smaller (for example, 1232 octets to guarantee zero fragmentation across standard IPv6 minimum-MTU links and common tunnels).
- **R6 (Drop fragmented DNS/UDP at firewall/edge)**: Requestors and network edges MAY drop fragmented DNS-over-UDP packets without performing IP reassembly -- specifically IPv4 packets with non-zero Fragment Offset (`FO != 0`) or More Fragments (`MF = 1`), and IPv6 packets carrying a Fragment Extension Header.
- **R7 (Fallback to alternative transport)**: Requestors MUST support fallback to an alternative transport such as DNS over TCP (RFC 7766) when receiving `TC=1` responses or when UDP delivery fails.

### 2.3 DNS Zone and Server Operators

- **R8 (Limit NS RRset size)**: Keep delegation `NS` RRsets concise to prevent oversized referrals and priming responses.
- **R9 (Limit A/AAAA RRset size)**: Avoid excessive `A` and `AAAA` glue or apex address records that inflate UDP replies past 1232-1400 octets.
- **R10 (Enable minimal responses)**: Configure `minimal-responses` (detailed in Appendix B) so authoritative servers omit non-essential Authority and Additional sections unless required by protocol rules (such as referrals or CNAME chains).
- **R11 (Compact DNSSEC algorithms)**: Prefer compact DNSSEC signature algorithms such as ECDSA (e.g., P-256) or EdDSA (Ed25519) over large RSA keys (2048+ bits) to keep signed responses and `DNSKEY` RRsets comfortably below fragmentation thresholds.

## 3. Payload Size Reference Thresholds

| Threshold                     | Octets | Derivation / Context                                                      |
| ----------------------------- | ------ | ------------------------------------------------------------------------- |
| RFC 4035 DNSSEC minimum       | 1220   | Minimum EDNS(0) UDP buffer size required by RFC 4035                      |
| DNS Flag Day 2020 default     | 1232   | 1280 (IPv6 minimum MTU) - 40 (IPv6 header) - 8 (UDP header)               |
| RFC 9715 recommended ceiling  | 1400   | Recommended upper bound for requestor EDNS(0) and responder replies       |
| Classic Ethernet IPv4 max UDP | 1472   | 1500 MTU - 20 (IPv4 header) - 8 (UDP header); unsafe across tunnels/PPPoE |

## 4. Implementation Survey (Appendix C)

RFC 9715 Appendix C documents fragmentation-avoidance defaults and socket options across major production DNS implementations:

- **BIND 9**: Defaults EDNS(0) UDP size to 1232 octets (`max-udp-size` / `edns-udp-size`), uses `IP_PMTUDISC_OMIT` on Linux when available, and supports `minimal-responses`.
- **Knot DNS / Knot Resolver**: Sets conservative 1232-octet UDP limits and avoids kernel PMTUD state poisoning on UDP sockets.
- **PowerDNS**: Configures `udp-truncation-threshold` (commonly 1232) and sets `DF` / non-PMTUD socket flags where supported.
- **Unbound**: Uses `edns-buffer-size: 1232` default and falls back cleanly to TCP on `TC=1`.

## 5. Implementation Guidance

- Always pair UDP size caps (1232 or <= 1400 octets) with working DNS-over-TCP (RFC 7766) listener and client fallback; capping UDP without TCP breaks large DNSSEC and TXT responses.
- On Linux responders, probe for `IP_PMTUDISC_OMIT` at socket initialization and fall back to `IP_PMTUDISC_DONT` rather than leaving default `IP_PMTUDISC_WANT` active.
- When handling `EMSGSIZE` on `sendmsg()`, emit a minimal truncated reply (`TC=1`, original question section) rather than silently dropping the query.
