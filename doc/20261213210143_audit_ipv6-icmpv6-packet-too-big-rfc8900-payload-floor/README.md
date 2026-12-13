# Audit — IPv6 ICMPv6 Packet Too Big and RFC 8900 Payload Floor (firewall / load-balancer rulesets)

Issue: developing-today/code#25215 · Source: batch 21513-b126, Track B (B166–B168) follow-up; supplement `research-supplement-rfc8200-rfc8201-ipv6-path-mtu-discovery-fragmentation-21513-b126-v1` · Refs #21513, #18437, #20785

## Purpose

Verify, for every firewall and load-balancer ruleset in scope, two properties that
Path MTU Discovery (PMTUD, RFC 8201) and the IPv6 minimum-link-MTU regime depend on:

1. **ICMPv6 Type 2 (Packet Too Big) is permitted end-to-end.** PMTUD is not optional
   in IPv6: routers never fragment (RFC 8200 §4.5), so a dropped PTB silently
   black-holes any flow whose packets exceed the path MTU. A ruleset that filters
   ICMPv6 wholesale — or rate-limits PTB to zero — breaks PMTUD while leaving
   small-packet traffic apparently healthy, which makes this the classic
   "ping works, TLS hangs" failure.
2. **Unprobed IPv6 UDP payloads stay within the 1280-octet floor.** RFC 8900
   documents that IP fragmentation is fragile and that protocols must not assume
   delivery above the IPv6 minimum MTU (1280 octets, RFC 8200 §5) without a
   working probing mechanism (e.g. PLPMTUD, RFC 8899). A sender that emits
   unprobed UDP datagrams larger than 1280 octets — or a middlebox that strips
   the signals PLPMTUD needs — reintroduces exactly the fragility RFC 8900
   catalogues.

## Scope

- Perimeter and internal firewall rulesets (stateful and stateless ACLs).
- Load-balancer listener / pool configurations that terminate or pass through IPv6.
- Cloud security groups / network ACLs attached to IPv6 subnets.
- Host firewall defaults shipped by configuration management (nftables / ip6tables / pf).

Out of scope: IPv4 PMTUD (ICMP Type 3 Code 4) except where a dual-stack ruleset
shares one ICMP policy object for both families — flag those for the IPv4 audit.

## Checklist A — ICMPv6 Packet Too Big (Type 2)

- [ ] A1. An explicit **allow** exists for ICMPv6 Type 2 inbound toward every
      IPv6 endpoint that originates traffic (servers _and_ clients — PTB is
      delivered to the sender of the oversized packet).
- [ ] A2. The allow is not shadowed by an earlier blanket ICMPv6 deny, a
      "drop all ICMP" default, or a geo/zone rule evaluated first.
- [ ] A3. PTB is exempt from, or generously budgeted in, any ICMP rate limiter;
      a limiter that drops PTB under load recreates the black hole precisely
      when the network is busiest.
- [ ] A4. Stateful inspection accepts PTB as related to the flow that triggered
      it (the PTB payload quotes the invoking packet); stateless rules do not
      require a matching outbound entry for Type 2.
- [ ] A5. Load balancers forward PTB to the real server / originating member
      rather than consuming it at the VIP, unless the LB itself originated the
      oversized packet (e.g. tunnel encapsulation it added).
- [ ] A6. Tunnel overlays (GRE, IPsec, WireGuard, VXLAN over IPv6) either pass
      PTB through or translate an inner/outer MTU shortfall into a PTB toward
      the original sender with the reduced MTU; verify the advertised MTU in
      generated PTBs equals tunnel MTU, not link MTU.
- [ ] A7. No rule rewrites or zeroes the MTU field of PTB messages.
- [ ] A8. Logging samples PTB permits at a rate that makes a sudden PTB storm
      (a sign of an MTU change or an attack) visible, without logging cost
      becoming a reason to drop.

## Checklist B — RFC 8900 payload floor for unprobed UDP

- [ ] B1. Inventory UDP-based services (DNS, QUIC/HTTP-3, NTP, SIP, WireGuard,
      game/telemetry protocols) and record each one's maximum emitted datagram
      size on IPv6.
- [ ] B2. Any service emitting > 1280-octet IPv6 UDP datagrams without a probing
      mechanism (PLPMTUD RFC 8899, or QUIC's MTU probing) is flagged; the
      default remediation is capping at 1280 until probing is implemented.
- [ ] B3. QUIC endpoints: confirm PMTU probing is enabled and that ICMP PTB is
      not the _only_ signal relied on (RFC 8900 §3: ICMP is routinely filtered
      elsewhere on the Internet; black-hole detection must exist).
- [ ] B4. DNS: EDNS buffer size advertisements over IPv6 UDP stay ≤ 1280
      (per current flag-day practice) so responses do not depend on
      fragmentation or PMTUD.
- [ ] B5. Middleboxes in scope do not strip or truncate the quoted packet inside
      PTB, and do not drop IPv6 fragments wholesale in a way that also catches
      atomic fragments needed by in-flight transition mechanisms — any fragment
      policy is documented with its RFC 8900 fragility rationale.
- [ ] B6. Load-balancer UDP listeners preserve the client's datagram size
      behaviour: no coalescing or padding that pushes a ≤1280 client datagram
      over the floor toward the backend.

## Verification procedure

1. From a test host behind each ruleset, send IPv6 UDP/TCP packets of
   1500 octets toward a reflector beyond a known 1280-MTU hop; confirm a PTB
   quoting MTU 1280 is received (e.g. `ping6 -M do -s 1472`, `tracepath6`,
   or a scapy probe) — record per-ruleset pass/fail.
2. Confirm the sender's stack lowers its cached PMTU (route/cache entry at 1280) after the PTB; a received-but-ignored PTB is a host finding, not a
   ruleset pass.
3. Negative test: temporarily confirm monitoring alarms on the PTB-drop
   counter before any ruleset change that touches ICMP policy.
4. For each B-item service, capture one maximum-size datagram on the wire
   (`tcpdump -i any ip6 and udp`) and compare against the 1280 floor or its
   documented probing mechanism.

## Findings record

| Ruleset / LB         | A1–A8 result | B1–B6 result | PTB probe evidence | Owner | Follow-up |
| -------------------- | ------------ | ------------ | ------------------ | ----- | --------- |
| _(fill per ruleset)_ |              |              |                    |       |           |

Any A-item failure is a **high** finding (silent data-path black hole). Any
B-item failure is **normal** unless the service is on a path where fragments
are known-dropped, in which case it is also high.

## References

- RFC 8200 §5 (1280-octet minimum link MTU), §4.5 (source-only fragmentation)
- RFC 8201 (Path MTU Discovery for IPv6)
- RFC 4443 (ICMPv6; Type 2 Packet Too Big)
- RFC 8899 (PLPMTUD)
- RFC 8900 (IP Fragmentation Considered Fragile)
