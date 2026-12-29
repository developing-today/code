# RFC 10055: Configuring UDP Sockets for ECN on Common Platforms

- **RFC Number:** 10055
- **Title:** Configuring UDP Sockets for Explicit Congestion Notification (ECN) for Common Platforms
- **Status:** Informational (IETF Stream)
- **Published:** October 2026
- **Author:** M. Duke
- **Working Group / Area:** Transport and Services Working Group (TSVWG) / Web and Internet Transport (WIT)
- **DOI:** `https://doi.org/10.17487/RFC10055`
- **Canonical URL:** `https://www.rfc-editor.org/info/rfc10055/`
- **Normative Base:** RFC 2474 (DS Field), RFC 3168 (ECN), RFC 9330 (L4S Architecture)

## 1. Purpose and Scope

While TCP consumes the 2-bit IP Explicit Congestion Notification (ECN) field inside the kernel, user-space UDP transports -- notably QUIC (RFC 9000) and L4S (RFC 9330), as well as RTP/UDP (RFC 6679 / RFC 8888) and DTLS/SCTP/UDP (RFC 8261) -- must read and write IP-header ECN bits via socket APIs. RFC 10055 documents empirical C/C++ UDP socket behavior discovered while implementing QUIC ECN support in Chromium (`udp_socket_posix.cc`, `udp_socket_win.cc`) and verified by the `ecn-examples` repository across **Linux/Android**, **Apple (macOS/iOS)**, **FreeBSD**, and **Windows** (Windows 10 Build 20348+).

Scope boundaries:

- Informational snapshot of OS socket APIs; does not standardize or bind OS vendors.
- Addresses the 2-bit ECN field in the IPv4 ToS / IPv6 Traffic Class byte (lower 2 bits alongside the 6-bit DSCP per RFC 2474); does **not** cover UDP Transport Options (RFC 9868).
- Throughout RFC 10055, "Linux" guidance also applies to Android, and "Apple" applies to both macOS and iOS. Apple also provides `NWProtocolIP.Metadata` in Network.framework as an alternative to BSD socket options.

## 2. Receiving Incoming ECN Codepoints

Receiving ECN requires two steps: (1) enabling ECN ancillary reporting on the socket, and (2) extracting the `cmsg` control message via `recvmsg()` (or `recvmmsg()` on Linux).

### 2.1 Enabling Reception (`setsockopt()` / Winsock)

| Platform            | IPv4 Socket                                                 | IPv6-Only Socket                                                | Dual-Stack IPv6 Socket (receiving IPv4)                                                                                     |
| ------------------- | ----------------------------------------------------------- | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| **Linux / Android** | `setsockopt(IPPROTO_IP, IP_RECVTOS, true)`                  | `setsockopt(IPPROTO_IPV6, IPV6_RECVTCLASS, true)`               | MUST set **both** `IPV6_RECVTCLASS` and `IP_RECVTOS`.                                                                       |
| **Apple / FreeBSD** | `setsockopt(IPPROTO_IP, IP_RECVTOS, true)`                  | `setsockopt(IPPROTO_IPV6, IPV6_RECVTCLASS, true)`               | `IPV6_RECVTCLASS` alone suffices (no `IP_RECVTOS` needed).                                                                  |
| **Windows**         | `WSASetRecvIPEcn()` or `setsockopt(IPPROTO_IP, IP_RECVECN)` | `WSASetRecvIPEcn()` or `setsockopt(IPPROTO_IPV6, IPV6_RECVECN)` | `WSASetRecvIPEcn()` does NOT enable IPv4 reporting on dual-stack IPv6; MUST also call `setsockopt(IPPROTO_IP, IP_RECVECN)`. |

- **Windows IPv4-Mapped IPv6 Gotcha:** If a socket is bound to an IPv4-mapped IPv6 address (`::ffff:<IPv4>` per RFC 4291 Section 2.5.5.2), `WSASetRecvIPEcn()` fails with `EINVAL`; applications MUST fall back to explicit `setsockopt()` with `IP_RECVECN`.

### 2.2 Extracting Incoming `cmsg` Ancillary Data (`recvmsg()` / `recvmmsg()`)

| Platform            | Packet Family / Socket              | `cmsg_level`   | `cmsg_type`   | Payload Type    | Value Format                                             |
| ------------------- | ----------------------------------- | -------------- | ------------- | --------------- | -------------------------------------------------------- |
| **Linux / Android** | UDP/IPv4 (IPv4 or dual-stack IPv6)  | `IPPROTO_IP`   | `IP_TOS`      | `unsigned char` | Full DSCP+ECN byte; mask `& 0x03` for ECN.               |
| **Linux / Android** | UDP/IPv6 (IPv6 socket)              | `IPPROTO_IPV6` | `IPV6_TCLASS` | `int`           | Full DSCP+ECN byte; mask `& 0x03` for ECN.               |
| **Apple / FreeBSD** | UDP/IPv4 on IPv4 socket             | `IPPROTO_IP`   | `IP_RECVTOS`  | `unsigned char` | Full DSCP+ECN byte; mask `& 0x03` for ECN.               |
| **Apple / FreeBSD** | UDP/IPv6 or UDP/IPv4 on IPv6 socket | `IPPROTO_IPV6` | `IPV6_TCLASS` | `int`           | Full DSCP+ECN byte; mask `& 0x03` for ECN.               |
| **Windows**         | UDP/IPv4                            | `IPPROTO_IP`   | `IP_ECN`      | `int`           | **Isolated 2-bit ECN codepoint** (no bitmasking needed). |
| **Windows**         | UDP/IPv6                            | `IPPROTO_IPV6` | `IPV6_ECN`    | `int`           | **Isolated 2-bit ECN codepoint** (no bitmasking needed). |

Note the subtle POSIX divergence on IPv4 receive `cmsg_type`: Linux reports `IP_TOS`, whereas Apple and FreeBSD report `IP_RECVTOS`.

## 3. Sending Outgoing ECN Codepoints

Single-connection sockets can set ECN per-socket for lower overhead; multiplexed server sockets serving peers with heterogeneous ECN capabilities should mark ECN per-packet via `sendmsg()` (or `sendmmsg()` on Linux).

### 3.1 Per-Socket Configuration (`setsockopt()`)

| Platform            | IPv4 on IPv4 Socket      | IPv6 on IPv6 Socket            | IPv4 on Dual-Stack IPv6 Socket | Payload Type |
| ------------------- | ------------------------ | ------------------------------ | ------------------------------ | ------------ |
| **Linux / Android** | `IPPROTO_IP` / `IP_TOS`  | `IPPROTO_IPV6` / `IPV6_TCLASS` | `IPPROTO_IP` / `IP_TOS`        | `int`        |
| **Apple / FreeBSD** | `IPPROTO_IP` / `IP_TOS`  | `IPPROTO_IPV6` / `IPV6_TCLASS` | `IPPROTO_IPV6` / `IPV6_TCLASS` | `int`        |
| **Windows**         | Not supported per-socket | Not supported per-socket       | Not supported per-socket       | N/A          |

- **DSCP Preservation Caveat:** On all non-Apple POSIX platforms, `setsockopt()` on `IP_TOS` / `IPV6_TCLASS` overwrites the upper 6-bit DSCP field as well. Applications should read the current value via `getsockopt()` and preserve the DSCP bits (with synchronization if multi-threaded).

### 3.2 Per-Packet Configuration (`sendmsg()` / `sendmmsg()` `cmsg`)

| Platform            | IPv4 on IPv4 Socket                       | IPv6 on IPv6 Socket                    | IPv4 on Dual-Stack IPv6 Socket         |
| ------------------- | ----------------------------------------- | -------------------------------------- | -------------------------------------- |
| **Linux / Android** | `IPPROTO_IP` / `IP_TOS` (`int`)           | `IPPROTO_IPV6` / `IPV6_TCLASS` (`int`) | `IPPROTO_IP` / `IP_TOS` (`int`)        |
| **Apple**           | `IPPROTO_IP` / `IP_TOS` (`int`)           | `IPPROTO_IPV6` / `IPV6_TCLASS` (`int`) | `IPPROTO_IPV6` / `IPV6_TCLASS` (`int`) |
| **FreeBSD**         | `IPPROTO_IP` / `IP_TOS` (`unsigned char`) | `IPPROTO_IPV6` / `IPV6_TCLASS` (`int`) | `IPPROTO_IPV6` / `IPV6_TCLASS` (`int`) |
| **Windows**         | `IPPROTO_IP` / `IP_ECN`                   | `IPPROTO_IPV6` / `IPV6_ECN`            | `IPPROTO_IP` / `IP_ECN` (IPv4)         |

Note the FreeBSD `unsigned char` payload type requirement for outgoing `IP_TOS` `cmsg` versus `int` on Apple and Linux.

## 4. Security, Privacy, and IANA Considerations

- **Security:** Inherits ECN security properties from RFC 3168 and RFC 9330 with no additional protocol attack surface.
- **OS Fingerprinting Privacy Risk:** Enabling UDP ECN on only a subset of operating systems lets remote peers infer the host OS; documenting cross-platform APIs helps applications achieve uniform ECN deployment and reduce OS fingerprinting.
- **IANA Considerations:** RFC 10055 defines no IANA actions.
