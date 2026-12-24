# RFC 6458: Sockets API Extensions for the Stream Control Transmission Protocol (SCTP)

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b567` (`code-producer-seat`)
- **Cells**: `B754`, `B755`, `B756`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

RFC 6458 (_"Sockets API Extensions for the Stream Control Transmission Protocol (SCTP)"_, Informational, authored by R. Stewart, M. Tuexen, K. Poon, P. Lei, and V. Yasevich) defines the standard POSIX-style sockets API mapping for SCTP. It balances backward compatibility for TCP-style applications with direct access to SCTP-native capabilities including multi-homing, multi-streaming, message boundaries, and consolidated event notifications.

## Two Socket Styles

1. **One-to-One Style (`SOCK_STREAM`, `IPPROTO_SCTP`)**: Mirrors TCP socket semantics where each socket descriptor represents a single SCTP association, easing migration of existing TCP applications.
2. **One-to-Many Style (`SOCK_SEQPACKET`, `IPPROTO_SCTP`)**: Mirrors connectionless UDP semantics where a single socket descriptor manages multiple concurrent SCTP associations, each identified by a unique `sctp_assoc_t` association identifier.
   - `listen()` enables accepting inbound associations when `backlog` is non-zero; calling `accept()` on a one-to-many socket is unsupported and returns `EOPNOTSUPP`.
   - Multiple `connect()` calls may be issued on the same one-to-many socket to establish distinct associations (unlike UDP `connect()`).

## Multi-Homing, Message Delivery & Flow Semantics

- **Multi-Homed Binding (`sctp_bindx()`)**: While standard `bind()` binds a single local address, RFC 6458 introduces `sctp_bindx()` so an SCTP endpoint can associate itself with multiple local IPv4/IPv6 addresses for multi-homing failover.
- **Partial Delivery & Interleaving (`SCTP_FRAGMENT_INTERLEAVE`)**: Only one message at a time may be partially delivered on a given stream by default; the `SCTP_FRAGMENT_INTERLEAVE` socket option controls interleaving behavior across both one-to-one and one-to-many sockets.
- **No Half-Close (`MSG_EOF`)**: Because SCTP does not support TCP-style half-close semantics, `MSG_EOF` is not a valid flag when initiating a connection via `sendto()` or `sendmsg()`.
- **Backpressure & Stalled Associations**: When a peer stops reading, outbound messages queue until the socket send buffer fills, after which subsequent writes block or fail with `EAGAIN` / `EWOULDBLOCK` on non-blocking sockets.

## Primary Sources

- [RFC Editor: RFC 6458 -- Sockets API Extensions for the Stream Control Transmission Protocol (SCTP)](https://www.rfc-editor.org/info/rfc6458/)
- [RFC Editor: RFCs about SCTP](https://www.rfc-editor.org/subjects/sctp/)
