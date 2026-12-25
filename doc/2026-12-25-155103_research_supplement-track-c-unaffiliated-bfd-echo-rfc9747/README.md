# Research Supplement: Track C (C907-C909) -- RFC 9747 Unaffiliated Bidirectional Forwarding Detection (BFD) Echo

- Batch: 21513-b685 (`primary-producer-seat`)
- Story / Programme Refs: Refs #21513, Refs #18437, Refs #20785
- Primary Source: [RFC 9747: Unaffiliated Bidirectional Forwarding Detection (BFD) Echo](https://www.rfc-editor.org/info/rfc9747/) (W. Cheng, R. Wang, X. Min, Ed., R. Rahman, R. Boddireddy, IETF BFD WG, March 2025; updates RFC 5880)
- Scope: Single-hop IPv4/IPv6 BFD Echo-only liveness detection that requires BFD support only on the local initiator while the adjacent peer simply loops packets back via standard IP forwarding.

## 1. Protocol Mechanics and RFC 5880 Updates

RFC 9747 decouples the BFD Echo function from BFD Asynchronous and Demand control sessions so that a BFD-capable device (Device A) can rapidly detect single-hop forwarding-path failures to an adjacent IP forwarder (Device B -- e.g., a VM host, CPE, or IoT gateway) that implements no BFD protocol logic at all.

1. **Packet Format, Encapsulation, and Single-Hop GTSM Enforcement (Section 2)**:
   - Device A sends standard RFC 5880 BFD Control packets as Unaffiliated BFD Echo packets over **UDP destination port 3785** (RFC 5881), setting one of its own IP addresses as the destination IP so Device B loops them back through normal IP forwarding without parsing BFD headers.
   - **Strict Single-Hop TTL/Hop Limit Check**: All transmitted Unaffiliated BFD Echo packets MUST have IPv4 TTL or IPv6 Hop Limit = **255**. All received looped packets MUST have TTL or Hop Limit = **254** (per RFC 5082 GTSM single-hop verification); any other value MUST be dropped. (Multihop paths are unsupported because the first hop loops packets immediately.)
   - **Demultiplexing**: Initial packets with `Your Discriminator = 0` are demultiplexed by source IP or UDP source port; once the local discriminator is looped back, subsequent packets are demultiplexed strictly by `Your Discriminator` (RFC 5880 Section 6.3).
2. **State Machine, Pacing, and Mandatory Field Initialization (Section 2)**:
   - Device A runs the RFC 5880 Section 6.2 state machine locally using its own looped packets rather than remote Control packets; the **AdminDown** state is not used.
   - **Pacing & Fault Trigger**: Starts at a slow rate (<= 1 packet/second) until `Up`, then switches to the locally provisioned Up-state transmission interval; reverts to slow rate when `Down`. Losing `Detect Mult` consecutive Echo packets transitions `bfd.SessionState` to `Down` and sets `bfd.LocalDiag = 2` (`Echo Function Failed`).
   - **Uninitialized Memory Protection (Sections 2 & 5)**: Even though timer fields are ignored on receipt and MUST NOT be used to compute Detection Time, every field MUST be explicitly populated to prevent leaking uninitialized memory:
     - `My Discriminator`: provisioned local discriminator.
     - `Your Discriminator`: `0` initially, then looped `My Discriminator`.
     - `Desired Min TX Interval`: recommended `1,000,000` microseconds (1 s); ignored on receipt.
     - `Required Min RX Interval`: recommended `1,000,000` microseconds (1 s); ignored on receipt.
     - `Required Min Echo RX Interval`: recommended `0`; ignored on receipt.
     - `Detect Mult`: provisioned max consecutive lost Echo packets.
3. **Normative Updates to RFC 5880 (Section 3)**:
   - Amends Sections 3.2, 6.1, 6.4, 6.8, 6.8.3, and 6.8.9 of RFC 5880 to scope prior rules ("Echo requires an Up Asynchronous/Demand session and non-zero remote Required Min Echo RX Interval") exclusively to Affiliated BFD Echo, permitting Echo to run independently.
4. **Operational & Security Constraints (Sections 4-5)**:
   - Device B must perform IP forwarding and **cannot enforce Unicast Strict RPF (RFC 3704)** on the interface, or looped packets with Device A's source/destination IP will be dropped.
   - Because Echo packets can be spoofed for DoS against the loopback device, including the RFC 5880 **Authentication Section** is RECOMMENDED.
   - Coexistence with other BFD sessions on Device A requires distinct remote systems and distinct local discriminators.

## 2. Design Takeaways for developing-today/code

- **Zero-Cooperation Peer Liveness Probes**: Unaffiliated BFD Echo provides a clean blueprint for single-hop link/bridge health probes against minimal or third-party peers (embedded/IoT gateways, container hosts) that cannot run a full bidirectional liveness state machine.
- **Hardened Probe Packet Hygiene**: Enforce strict hop-count bounds (`TX=255`, `RX=254`), zero/deterministic initialization of ignored header fields to eliminate memory-disclosure side channels, and authenticated probe payloads to block spoofed loopback DoS.
