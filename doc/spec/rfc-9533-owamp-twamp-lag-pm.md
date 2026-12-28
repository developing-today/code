# RFC 9533: OWAMP and TWAMP Extensions for Performance Measurement on a Link Aggregation Group

- **Status:** Proposed Standard (January 2024)
- **Working Group / Area:** IPPM / Operations and Management (OPS)
- **Authors:** Z. Li, T. Zhou, J. Guo, G. Mirsky, R. Gandhi
- **DOI:** `10.17487/RFC9533`
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9533/
- **Extends:** RFC 4656 (OWAMP), RFC 5357 (TWAMP)
- **Related Standards:** IEEE 802.1AX (Link Aggregation Group), RFC 8668 (Advertising Layer 2 Bundle Member Link Attributes in IS-IS)

## 1. Overview & Motivation

A Link Aggregation Group (LAG, IEEE 802.1AX) bundles multiple physical member links between two directly connected nodes into a single logical interface. Standard OWAMP (RFC 4656) and TWAMP (RFC 5357) test sessions run over the logical LAG interface, meaning load balancing hashes test packets across member links and prevents operators from measuring per-member-link delay, jitter, and packet loss.

RFC 9533 defines **micro sessions** -- one OWAMP or TWAMP test session bound to each individual physical member link of a directly connected LAG -- enabling per-member-link performance measurement (complementing IS-IS L2 bundle member link telemetry in RFC 8668).

## 2. Micro-Session Architecture

- A single control request establishes micro sessions across all active member links of a LAG between two directly connected peers.
- All micro sessions belonging to the same LAG share the **same Sender and Receiver IP addresses**.
- All micro sessions belonging to the same LAG are **RECOMMENDED** to share the **same UDP Sender and Receiver port pair** to simplify configuration and firewalling.
- Demultiplexing and correlation rely on the physical receiving member link plus explicit Micro-session IDs (for TWAMP).

## 3. Control Protocol Extensions

### 3.1 OWAMP-Control (`Request-OW-Micro-Sessions`)

- **IANA Registry:** `OWAMP-Control Command Numbers`
- **Command Number:** `5`
- **Description:** `Request-OW-Micro-Sessions`
- **Behavior:** Builds OWAMP micro sessions for all member links of the LAG. On the receiving side, micro OWAMP-Test correlates incoming packets by the **receiving physical member link** and discards packets that do not match an active micro session on that member link.

### 3.2 TWAMP-Control (`Request-TW-Micro-Sessions`)

- **IANA Registry:** `TWAMP-Control Command Numbers`
- **Command Number:** `11`
- **Description:** `Request-TW-Micro-Sessions`
- **Behavior:** Establishes bidirectional TWAMP micro sessions across all member links of the LAG, binding each member link to unique `Sender Micro-session ID` and `Reflector Micro-session ID` values.

## 4. Micro TWAMP-Test Packet Extensions

RFC 9533 extends both **Unauthenticated** and **Authenticated/Encrypted** TWAMP-Test Sender and Reflector packet formats with two 2-octet (16-bit) identifier fields:

| Field                        | Size     | Semantics                                                                                                                                             |
| ---------------------------- | -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Sender Micro-session ID`    | 2 octets | Locally unique identifier for the micro session within the TWAMP session at the Session-Sender.                                                       |
| `Reflector Micro-session ID` | 2 octets | Locally unique identifier for the micro session within the TWAMP session at the Session-Reflector. Set to `0` by the Session-Sender if not yet known. |

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|    Sender Micro-session ID    |  Reflector Micro-session ID   |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

## 5. Packet Processing & Validation Rules

### 5.1 Session-Sender Transmission

1. For each LAG member link, the Session-Sender transmits a micro TWAMP-Test packet directly out that specific member link.
2. It populates `Sender Micro-session ID` with the member link's local sender ID and `Reflector Micro-session ID` with the peer's reflector ID if known, or `0` if unknown.

### 5.2 Session-Reflector Reception & Reflection

1. Upon receiving a micro TWAMP-Test packet on a physical LAG member link, the Session-Reflector correlates the packet with the micro session bound to that **receiving member link**.
2. If the received `Reflector Micro-session ID` is non-zero, the Session-Reflector MUST validate that it matches the local reflector ID for that member link; on mismatch, the packet MUST be discarded.
3. In the reflected packet, the Session-Reflector copies the received `Sender Micro-session ID` verbatim and sets `Reflector Micro-session ID` to its own local reflector ID for that member link, transmitting the reply over the corresponding member link.

### 5.3 Session-Sender Reception

1. Upon receiving a reflected micro TWAMP-Test packet on a member link, the Session-Sender validates **both**:
   - `Sender Micro-session ID` matches the expected local ID for the receiving member link.
   - `Reflector Micro-session ID` matches the expected peer reflector ID (confirming proper Reflector behavior and member-link symmetry).
2. On any validation failure, the Session-Sender MUST discard the packet.

## 6. Security Considerations

RFC 9533 inherits the security models, authentication, encryption, and threat mitigations of OWAMP (RFC 4656) and TWAMP (RFC 5357). Because micro sessions operate over a directly connected single-hop LAG, link-layer access control and standard OWAMP/TWAMP authenticated/encrypted modes protect control negotiation and test packet integrity.

## 7. IANA Considerations

| Registry                        | Value | Description                 | Reference |
| ------------------------------- | ----- | --------------------------- | --------- |
| `OWAMP-Control Command Numbers` | `5`   | `Request-OW-Micro-Sessions` | RFC 9533  |
| `TWAMP-Control Command Numbers` | `11`  | `Request-TW-Micro-Sessions` | RFC 9533  |
