# RFC 9521: Bidirectional Forwarding Detection (BFD) for Generic Network Virtualization Encapsulation (Geneve)

- **RFC:** [RFC 9521](https://www.rfc-editor.org/info/rfc9521/)
- **DOI:** `10.17487/RFC9521`
- **Status:** Proposed Standard (NVO3 Working Group, Routing Area)
- **Published:** January 2024
- **Authors:** X. Min, G. Mirsky, S. Pallagatti, J. Tantsura, S. Aldrin
- **Scope:** Specifies single-hop asynchronous Bidirectional Forwarding Detection (BFD) over Geneve tunnels between Network Virtualization Edges (NVEs).

## 1. Architecture and Scope

RFC 9521 enables rapid data-plane continuity checks between two Geneve (RFC 8926) tunnel endpoints (NVEs) using BFD asynchronous mode (RFC 5880) with single-hop semantics (RFC 5881):

- **Endpoints:** BFD control packets are originated and terminated at Virtual Access Points (VAPs, RFC 7365 / RFC 8014) hosted on NVEs.
- **Out of Scope:** BFD Echo mode and Management VNI encapsulations are explicitly out of scope.
- **Congestion Control:** BFD over Geneve MUST operate within a Traffic-Managed Controlled Environment (TMCE) unless an explicit congestion-control mechanism is active.
- **Address Family Independence:** The outer underlay IP address family (IPv4 or IPv6) and inner overlay IP address family MAY differ independently.

## 2. Encapsulation Modes

The encapsulation format MUST match the payload mode configured on the VAP.

### 2.1 Ethernet Payload Mode (Section 4)

Used when the Geneve tunnel carries Ethernet frames between VAPs:

| Layer / Field                | Required Value                                                             |
| ---------------------------- | -------------------------------------------------------------------------- |
| Geneve `O` bit               | `1` (OAM control packet)                                                   |
| Geneve `C` bit               | `0` (unless critical options are present)                                  |
| Geneve `Protocol Type`       | `0x6558` (Transparent Ethernet Bridging)                                   |
| Geneve `VNI`                 | Originating VAP's Virtual Network Identifier                               |
| Inner Ethernet `Dst MAC`     | Terminating VAP MAC address                                                |
| Inner Ethernet `Src MAC`     | Originating VAP MAC address                                                |
| Inner IP `Src IP`            | Originating VAP IP, or `0.0.0.0` (IPv4) / `::/128` (IPv6) if unnumbered    |
| Inner IP `Dst IP`            | Terminating VAP IP, or `127.0.0.1` (IPv4) / `::1/128` (IPv6) if unnumbered |
| Inner IP `TTL` / `Hop Limit` | `255` (GTSM single-hop verification per RFC 5881)                          |
| Inner UDP `Dst Port`         | `3784` (BFD single-hop control)                                            |

### 2.2 IP Payload Mode (Section 5)

Used when the Geneve tunnel directly encapsulates IP packets without an inner Ethernet header:

| Layer / Field                | Required Value                               |
| ---------------------------- | -------------------------------------------- |
| Geneve `O` bit               | `1` (OAM control packet)                     |
| Geneve `C` bit               | `0`                                          |
| Geneve `Protocol Type`       | `0x0800` (IPv4) or `0x86DD` (IPv6)           |
| Geneve `VNI`                 | Originating VAP's Virtual Network Identifier |
| Inner IP `Src IP`            | Originating VAP IP address                   |
| Inner IP `Dst IP`            | Terminating VAP IP address                   |
| Inner IP `TTL` / `Hop Limit` | `255`                                        |
| Inner UDP `Dst Port`         | `3784`                                       |

## 3. Session Demultiplexing and Multi-Session Scaling

- **Initial Bootstrap (`Your Discriminator == 0`):**
  - Ethernet payload mode: demultiplex by `(VNI, inner Ethernet header, inner IP header)` and MAY additionally use the inner UDP source port.
  - IP payload mode: demultiplex by `(VNI, inner IP header)` and MAY additionally use the inner UDP source port.
- **Established Session (`Your Discriminator != 0`):** Demultiplex strictly by `Your Discriminator`.
- **Multiple Sessions per VNI:** Permitted when N-to-1 VAP-to-VNI mappings exist on an NVE.

## 4. Security and Operational Considerations

- **Authentication:** BFD authentication (RFC 5880) is RECOMMENDED to prevent spoofed session teardowns or state manipulation.
- **Session Scaling Guard:** Two NVEs hosting `N` VAPs each can accidentally create `N^2` full-mesh BFD sessions. Implementations MUST provide throttling and upper bounds on active sessions; operators are recommended to provision `N` sessions covering all `N` VAPs rather than `N^2`.
- **IANA Considerations:** RFC 9521 requires no IANA actions.
