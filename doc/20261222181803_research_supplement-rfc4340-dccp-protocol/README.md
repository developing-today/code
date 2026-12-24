# Research Supplement: RFC 4340 -- Datagram Congestion Control Protocol (DCCP)

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track B (`B727-B729`)
- **Batch**: `21513-b547` (`code-producer-seat`)
- **Primary Source**:
  - E. Kohler, M. Handley, S. Floyd (March 2006), _Datagram Congestion Control Protocol (DCCP)_, IETF RFC 4340 (Standards Track): https://www.rfc-editor.org/info/rfc4340/

## 1. Design Purpose and Modular Congestion Control (B727)

`RFC 4340` defines the **Datagram Congestion Control Protocol (DCCP)**, a Standards Track transport protocol providing a **congestion-controlled, unreliable datagram service** for applications such as streaming media and online games that prioritize timeliness over reliable in-order delivery.

- **Core Services**: Connection setup and teardown, explicit acknowledgement and loss detection, Path MTU discovery (`RFC 1191`), and pluggable congestion control via negotiable **Congestion Control IDs (CCIDs)** (e.g., TCP-like AIMD or TFRC-style smooth rate control).
- **Robustness Principle (Section 3.6)**: Following `RFC 793` and `RFC 3360`, DCCP processors MUST NOT reset a connection merely because a `Reserved` header field carries a non-zero value, preserving forward extensibility.

## 2. Half-Connections, Feature Negotiation, and Packet Sequencing (B728)

### Half-Connections and Features (Sections 3.2 & 3.3)

- A bidirectional DCCP connection between hosts `A` and `B` consists of two **half-connections**, each with a dedicated `HC-Sender` and `HC-Receiver` (e.g., `A` is `HC-Sender` and `B` is `HC-Receiver` in the `A`-to-`B` half-connection).
- A **feature** is a connection attribute agreed upon by both endpoints; each feature number corresponds to two independently negotiated directional values (`F/A` at feature location `A`, `F/B` at feature location `B`), reconciled via either **server-priority** (ordered preference list) or **non-negotiable** rules.

### Packet-Based 48-Bit Sequencing (Section 4.2)

- Unlike TCP's byte-stream sequence numbers, DCCP sequence numbers increment by **one per packet** (including pure acknowledgements) so receivers can report packet loss accurately even for unreliable datagrams.
- `RFC 4340` notes a standard implementation technique: storing 48-bit DCCP sequence numbers in the most significant 48 bits of a 64-bit integer with the least significant 16 bits zeroed allows circular comparison `A < B` via conventional signed two's-complement arithmetic `(A - B) < 0`.

## 3. Packet Types and Connection State Machine (B729)

`RFC 4340` defines 10 core packet types (plus reserved/future extensions) driving a TCP-like three-phase lifecycle (three-way initiation handshake, data transfer, and termination):

| Packet Type                                   | Role                                                                             |
| --------------------------------------------- | -------------------------------------------------------------------------------- |
| `DCCP-Request` / `DCCP-Response`              | Client initiation and server reply in the three-way handshake                    |
| `DCCP-Data` / `DCCP-Ack` / `DCCP-DataAck`     | Unreliable application payload, pure acknowledgement, and piggybacked data+ack   |
| `DCCP-CloseReq` / `DCCP-Close` / `DCCP-Reset` | Server close request, endpoint close initiation, and normal/abnormal termination |
| `DCCP-Sync` / `DCCP-SyncAck`                  | Resynchronize sequence numbers after large bursts of packet loss                 |

### Key Lifecycle States (Section 4.3)

- **`CLOSED` / `LISTEN`**: Nonexistent connection and passive server listening states.
- **`REQUEST` / `RESPOND`**: Initial handshake states for client and server.
- **`PARTOPEN`**: Entered by the client upon receiving `DCCP-Response`; represents the third phase of the handshake. The client may already send application data in `PARTOPEN`, but it **MUST** include an Acknowledgement Number on every packet.
- **`OPEN`**: Full bidirectional data transfer state entered from `PARTOPEN` (client) and `RESPOND` (server).

## 4. Engineering Takeaways for Transport Protocol Specs

- **Separate Congestion Control from Reliability**: Decouple packet-level acknowledgement and CCID negotiation from retransmission so latency-sensitive workloads can shed stale packets without abandoning congestion fairness.
- **Handle Sequence-Number Wraparound Cleanly**: Use 48-bit-shifted 64-bit arithmetic and explicit `Sync`/`SyncAck` recovery paths to survive massive burst losses without desynchronizing sequence windows.
- **Ignore Unknown Reserved Bits**: Enforce `RFC 3360` forward-compatibility rules in header parsers so future protocol extensions do not trigger spurious `DCCP-Reset` teardown.
