# Research Supplement: RFC 9869 -- Datagram Packetization Layer Path MTU Discovery (DPLPMTUD) for UDP Options

- **Batch / Cell**: `21513-b421` / Track B (`B559-B561`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [RFC 9869: Datagram Packetization Layer Path MTU Discovery (DPLPMTUD) for UDP Options (G. Fairhurst, T. Jones, October 2025, Proposed Standard)](https://www.rfc-editor.org/info/rfc9869/)

## 1. Protocol Purpose and Scope

RFC 9869 specifies how a UDP Options sender implements Datagram Packetization Layer Path MTU Discovery (DPLPMTUD, Section 6.1 of RFC 8899) using the UDP Options packetization layer (RFC 9868). It requires support at both sender and receiver, applies to unicast paths (with one state machine per path under ECMP or multihoming; multicast is out of scope), and enables applications to discover and periodically verify the Maximum Packet Size (MPS) across a path.

## 2. UDP Options Probing Mechanism

- **REQ / RES / EOL Options**: Realized using the UDP Options Request (`REQ`) and Response (`RES`) options (Section 11.7 of RFC 9868) together with the End of Options List (`EOL`) option (Section 11.1 of RFC 9868) to pad probe packets to target sizes.
- **Three Probe Roles**:
  1. Confirm the path supports `BASE_PLPMTU` (RFC 8899 Section 5.1.4).
  2. Probe whether the path supports a larger `PLPMTU`.
  3. Periodically validate that the path still supports the current `PLPMTU`.
- **Confirmation and Application Use**: Receiving a datagram carrying the matching `RES` option confirms both that the probed packet size traversed the path and that the peer supports `RES`. The discovered `PLPMTU` sets either the maximum unfragmented datagram size or the maximum fragment size when using the UDP Fragmentation Option.

## 3. Path Changes and Black-Hole Resilience

RFC 9869 does not rely on network ICMP messages (though implementations may consume them as hints). Upper-layer protocols can trigger path validation upon observing high packet loss or repeated timeouts to provide black-hole protection (RFC 8899 Section 4.3), and implementations must be cautious when sharing PMTU state across interfaces or paths.

## 4. Relevance to `developing-today/code`

RFC 9869 pairs directly with RFC 8899 and RFC 9268 as a concrete Standards Track blueprint for stateless-UDP probe/response framing and path-change validation in datagram transports.

## 5. Verification Checklist for Integrator

- Verify the RFC Editor URL resolves and matches RFC 9869.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
