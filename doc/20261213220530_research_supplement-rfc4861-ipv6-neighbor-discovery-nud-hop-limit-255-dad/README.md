# Research Supplement: RFC 4861 -- IPv6 Neighbor Discovery (`NDP`), `NUD` & `Hop Limit = 255`

- **Batch**: `21513-b129` (`code-producer-seat`)
- **Track / Cells**: Track B (`B169`-`B171`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes IPv6 Neighbor Discovery (`NDP`), Neighbor Unreachability Detection (`NUD`), Hop Limit `255` off-link protection, and Duplicate Address Detection (`DAD`) mechanics from [RFC 4861: Neighbor Discovery for IP version 6 (IPv6)](https://www.rfc-editor.org/rfc/rfc4861.html) and [RFC 6957: Duplicate Address Detection Proxy](https://www.rfc-editor.org/info/rfc6957/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 ICMPv6 Layering, Hop Limit 255 & Link-Local Router Identity

- **Off-Link Spoofing Immunity (`Hop Limit = 255`)**: Every Neighbor Discovery message (Router Solicitation/Advertisement, Neighbor Solicitation/Advertisement, Redirect) is transmitted with an IPv6 Hop Limit of `255`, and receivers MUST verify that the incoming Hop Limit is still `255`. Because routers decrement Hop Limit on forwarding, any off-link sender attempting to inject forged Router Advertisements or Redirects is rejected at the receiver.
- **Renumbering Stability via Link-Local Addresses**: Routers identify themselves using link-local addresses (`fe80::/10`) in Router Advertisements and Redirects, allowing hosts to preserve default-router associations even when a site renumbers its global unicast prefixes.
- **Media Independence**: Placing address resolution on ICMPv6 instead of a link-layer-specific protocol like IPv4 ARP allows uniform operation across multicast and point-to-point links and permits standard IP-layer authentication where deployed.

### 2.2 Neighbor Unreachability Detection (`NUD`) & Half-Link Failures

- **Two-Way Forward Reachability**: Unlike IPv4 ARP, RFC 4861 includes Neighbor Unreachability Detection (`NUD`) in the base protocol. NUD tracks neighbor states (`INCOMPLETE`, `REACHABLE`, `STALE`, `DELAY`, `PROBE`) and requires positive confirmation of forward reachability (either upper-layer progress or solicited Neighbor Advertisements).
- **Half-Link Failure & Router Failover**: NUD detects asymmetric/half-link failures, failed routers, and changed link-layer addresses. By default, probing times out in 3 seconds when no response arrives, allowing a host with multiple default routers to fail over quickly to a working router without relying on static router-stability preferences.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                                               | Guardrail                                                                                                                          |
| ----------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| Off-link spoofed Router Advertisements or Redirects         | Failing to enforce the RFC 4861 `Hop Limit == 255` validation check in custom IPv6/ICMPv6 packet parsers | Reject any ND ICMPv6 packet whose IPv6 Hop Limit is not strictly `255` before updating neighbor or router caches                   |
| Blackholed traffic during asymmetric link or router failure | Treating stale neighbor cache entries as indefinitely reachable without running NUD probes               | Implement full NUD state transitions (`REACHABLE` -> `STALE` -> `DELAY` -> `PROBE`) and switch default routers on probe exhaustion |
| On-link rogue RA / neighbor spoofing on shared L2 segments  | Hop Limit 255 blocks off-link attackers only, not malicious hosts sharing the same L2 broadcast domain   | Deploy L2 RA Guard, DHCPv6 Guard, and ND inspection on access switches                                                             |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 4861: Neighbor Discovery for IP version 6 (IPv6) -- RFC Editor](https://www.rfc-editor.org/rfc/rfc4861.html)
- [RFC 6957: Duplicate Address Detection Proxy -- RFC Editor](https://www.rfc-editor.org/info/rfc6957/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Off-link spoofed Router Advertisements or Redirects | Failing to enforce the RFC 4861 `Hop Limit == 255` validation check in custom IPv6/ICMPv6 packet parsers | Reject any ND ICMPv6 packet whose IPv6 Hop Limit is not strictly `255` before updating neighbor or router caches |
  | Blackholed traffic during asymmetric link or router failure | Treating stale neighbor cache entries as indefinitely reachable without running NUD probes | Implement full NUD state transitions (`REACHABLE` -> `STALE` -> `DELAY` -> `PROBE`) and switch default routers on probe exhaustion |
  | On-link rogue RA / neighbor spoofing on shared L2 segments | Hop Limit 255 blocks off-link attackers only, not malicious hosts sharing the same L2 broadcast domain | Deploy L2 RA Guard, DHCPv6 Guard, and ND inspection on access switches |
