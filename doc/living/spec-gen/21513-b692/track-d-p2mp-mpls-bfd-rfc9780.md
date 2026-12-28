# RFC 9780: BFD for Multipoint Networks over Point-to-Multipoint MPLS LSPs

- Batch: `21513-b692` (Track D: `D916-D918`)
- Issues: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: [RFC 9780](https://www.rfc-editor.org/info/rfc9780/) -- _Bidirectional Forwarding Detection (BFD) for Multipoint Networks over Point-to-Multipoint MPLS Label Switched Paths (LSPs)_ (G. Mirsky, G. Mishra, D. Eastlake 3rd, IETF MPLS WG, May 2025, Proposed Standard; updates RFC 8562)

## 1. Scope and Multipoint BFD Architecture

RFC 9780 specifies how to run Multipoint Bidirectional Forwarding Detection (RFC 8562) and Active Tail notification (RFC 8563) over Point-to-Multipoint (P2MP) MPLS LSPs (RSVP-TE P2MP, mLDP) and P2MP SR-MPLS policies.

- **Head-to-Tail Demand Mode**: The ingress LSR (head) operates in `MultipointHead` Demand mode and transmits periodic BFD Control packets with `Your Discriminator = 0` over the P2MP MPLS tree.
- **Tail Demultiplexing**: Each egress LSR (tail) demultiplexes incoming Multipoint BFD sessions using the tuple `(source IP address, My Discriminator, multipoint tree identity)`.
- **ECMP Handling**: When load-balancing across ECMP links on the P2MP tree, Entropy Labels (RFC 6790) SHOULD be used rather than varying the UDP source port.

## 2. Encapsulation Modes and RFC 8562 Update

### 2.1 IP/UDP Encapsulation and Dummy IPv6 Prefix Update

RFC 9780 formally **updates RFC 8562 Section 5.8**:

- For IPv6-encapsulated MPLS echo and BFD OAM packets, the destination address SHOULD be selected from the IANA-allocated **Dummy IPv6 Prefix `100:0:0:1::/64`** (IPv6 Special-Purpose Address Registry attributes: `Source = True`, `Destination = False`, `Forwardable = False`, `Globally Reachable = False`).
- Use of IPv4-mapped IPv6 loopback addresses (`::ffff:7f00/104`, e.g., `::ffff:127.0.0.1/128`) is discouraged.

### 2.2 Non-IP G-ACh Encapsulation (Compact Wire Format)

To eliminate IP/UDP header overhead (saving up to `28` octets per BFD packet over IPv4/UDP and even more over IPv6/UDP), P2MP MPLS BFD supports non-IP encapsulation:

| Layer                  | Value / Requirement                                                                                                                        |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Bottom MPLS Label      | `GAL (13, S = 1)`                                                                                                                          |
| G-ACh Channel Type     | **`0x0013`** (Multipoint BFD Session, IANA-assigned)                                                                                       |
| Payload                | BFD Control Packet                                                                                                                         |
| Trailing Mandatory TLV | **Source Address TLV** (RFC 7212 Section 4.1) immediately following the BFD Control Packet so tails can still demultiplex by head identity |

## 3. Session Bootstrapping and Periodic Verification

1. **In-Band MPLS LSP Ping (RFC 6425 / RFC 8287)**:
   - Head sends an MPLS Echo Request carrying the **Target FEC Stack TLV** (identifying the P2MP tree) and the **BFD Discriminator TLV** (advertising the head's `My Discriminator`).
   - `Reply Mode = "Do not reply"` is RECOMMENDED to prevent implosion at the ingress LSR across large P2MP fan-outs.
   - Periodic LSP Ping verification MAY be sent at a substantially lower rate than the BFD Control packet interval to catch misrouted or silent-tail bootstrapping drift.
2. **Out-of-Band Control Plane (RFC 9026 Section 3.1.6)**:
   - Head advertises the **BFD Discriminator attribute** in BGP/MVPN or P2MP signaling so tails pre-provision session state without waiting for LSP Ping.

## 4. Active Tail Notification ("Head Notification without Polling", RFC 8563)

When the ingress LSR requires rapid notification of tail-side detection failures without polling every leaf:

- **Head Configuration**: Operates as `MultipointHead` with `bfd.RequiredMinRxInterval != 0`.
- **Tail Configuration**: Operates as `MultipointTail` with `bfd.SilentTail = 0`.
- **Failure Notification Behavior**:
  - Upon Control Detection Time expiry, the tail transmits an unsolicited BFD Control packet back to the head with `P = 1`, `Sta = Down`, `Diag = Control Detection Time Expired`, and `Your Discriminator = <session discriminator>`.
  - Transport back to the head uses either IP/UDP to destination port `4784` (multihop BFD, RFC 5883) or PW-ACH Channel Type `0x0007` (RFC 5885).
  - **Retransmission Cadence**: Tail sends an initial burst of `3` packets followed by `1` packet per second with `0%` to `25%` downward jitter until either the head responds with `F = 1` or the defect clears.
  - **Ingress Protection**: The ingress LSR is RECOMMENDED to rate-limit incoming tail BFD Control packets to mitigate control-plane overload during correlated tree failures.

## 5. Conformance Checklist and Implementation Invariants

1. Use `100:0:0:1::/64` (not `::ffff:7f00/104`) as the IPv6 OAM destination prefix for IP-encapsulated P2MP MPLS BFD per the RFC 8562 Section 5.8 update.
2. For non-IP G-ACh encapsulation, emit `GAL (S = 1)` + ACH Channel Type `0x0013` + BFD Control Packet + immediate Source Address TLV (RFC 7212 Section 4.1).
3. Demultiplex tail sessions on `(source IP, My Discriminator, multipoint tree identity)` and default LSP Ping bootstrap to `Reply Mode = "Do not reply"`.
4. Implement Active Tail failure bursts (`3` initial packets, then `1/s` with `0-25%` downward jitter, `P = 1`, `Sta = Down`) over UDP port `4784` or PW-ACH `0x0007` and rate-limit incoming notifications at the ingress LSR.
