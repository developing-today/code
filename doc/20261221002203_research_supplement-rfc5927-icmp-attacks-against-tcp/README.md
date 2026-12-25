# Research Supplement: RFC 5927 -- ICMP Attacks against TCP

- **Batch / Track / Cells**: `21513-b466` / Track B (TCP/IP & Transport Standards) / `B619-B621`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: F. Gont, _ICMP Attacks against TCP_, RFC 5927, Informational, July 2010.
  - RFC Editor: <https://www.rfc-editor.org/info/rfc5927/>
  - Final Internet-Draft archive: <https://datatracker.ietf.org/doc/html/draft-ietf-tcpm-icmp-attacks-12>

## 1. Threat Model and Attack Surface

ICMP (ICMPv4 per RFC 792 and ICMPv6 per RFC 4443) reports network-layer errors back to transport endpoints, embedding the triggering IP header and the first 64+ bits of the transport payload. Because off-path attackers can forge ICMP error packets containing guessed 4-tuples, naive TCP stacks that act unconditionally on ICMP errors are vulnerable to three blind attack classes analyzed in RFC 5927:

1. **Blind Connection-Reset Attack (Section 5)**: Forging "hard" ICMP Destination Unreachable errors (e.g., Protocol Unreachable, Port Unreachable, Fragmentation Needed) to cause a TCP endpoint to immediately abort an established connection.
2. **Blind Throughput-Reduction Attack (Section 6)**: Forging ICMP Source Quench messages (now deprecated) to trick TCP into repeatedly slashing its congestion window (`cwnd`).
3. **Blind Performance-Degrading (PMTUD) Attack (Section 7)**: Forging ICMP Fragmentation Needed (IPv4) or Packet Too Big (IPv6) errors with tiny Next-Hop MTU values to force Path MTU Discovery (RFC 1191 / RFC 1981) down to minimal segment sizes, severely degrading throughput and increasing framing overhead.

## 2. General Counter-Measures (Section 4)

RFC 5927 documents three general defenses applicable across ICMP error handling:

- **TCP Sequence Number Checking (Section 4.1)**: Extract the 32-bit TCP sequence number from the embedded TCP header inside the ICMP payload and verify that it falls within the current send window (`SND.UNA <= SEG.SEQ < SND.NXT`). Reject ICMP errors whose embedded sequence number is out of window.
- **Transport Port Randomization (Section 4.2)**: Randomize ephemeral source ports (complemented by RFC 6056) so off-path attackers must guess both the ephemeral port and an in-window sequence number.
- **Payload-Based Firewall Filtering (Section 4.3)**: Stateful packet filters (such as OpenBSD PF and FreeBSD) inspect the embedded TCP header inside ICMP errors and drop messages that do not match an active tracked connection and window.

## 3. Attack-Specific Defenses

- **Hard-error softening (Section 5.2)**: Treat ICMP "hard" errors received for established connections as soft errors (or defer teardown until retransmission thresholds are reached), preventing a single spoofed ICMP packet from resetting a long-lived session (e.g., BGP).
- **Source Quench ignoring (Section 6.2)**: Ignore ICMP Source Quench messages for TCP congestion control.
- **PMTUD validation with `MAXSEGRTO` (Section 7.2)**: Rather than immediately honoring an ICMP Packet Too Big / Fragmentation Needed message, record the pending MTU reduction and apply it only after observing corroborating retransmission timeouts (controlled by `MAXSEGRTO`, where `MAXSEGRTO = 1` provides practical protection and `0` reverts to legacy RFC 1191/1981 behavior).

## 4. Specification and Design Takeaways for Spec-Gen

- **Mandatory embedded-sequence verification**: Any spec-gen transport stack handling ICMP error callbacks must validate `SND.UNA <= embedded_seq < SND.NXT` before mutating connection state or PMTU caches.
- **No single-packet blind teardown**: Connection state machines should never transition directly from `ESTABLISHED` to `CLOSED` on an unauthenticated ICMP error alone.

## 5. Verification Checklist (Integrator / Reviewer)

- Verify all primary-source URLs resolve cleanly.
- Confirm the three blind attack classes, general counter-measures, and `MAXSEGRTO` PMTUD defense against RFC 5927.
- Confirm additive-only scope under `doc/20261221002203_research_supplement-rfc5927-icmp-attacks-against-tcp/README.md`.
