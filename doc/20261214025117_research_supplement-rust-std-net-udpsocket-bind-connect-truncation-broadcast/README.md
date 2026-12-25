# Research Supplement: Rust `std::net::UdpSocket` Binding, Connection & Truncation Semantics

- **Batch**: `21513-b138` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D181`-`D183`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes UDP socket binding, connected vs. unconnected datagram modes, receive-buffer truncation, and broadcast configuration from the official Rust standard library documentation for [`std::net::UdpSocket`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `UdpSocket::bind` & Unordered Datagram Semantics

- **Multi-Address Fallback**: `UdpSocket::bind<A: ToSocketAddrs>(addr: A) -> Result<UdpSocket>` attempts to bind each socket address yielded by `addr` in sequence and returns the first socket that succeeds; if all fail, it returns the error from the **last** attempted address. Dropping the `UdpSocket` closes the underlying OS socket.
- **Unordered, Unreliable Delivery**: Reflecting IETF RFC 768, `UdpSocket` provides datagram boundaries without delivery guarantees, ordering, or congestion control.
- **Silent Buffer Truncation**: `recv_from(&mut buf)` receives a single datagram message and returns `(amt, src)`. **If `buf` is smaller than the incoming datagram, excess bytes are silently cut off (truncated)** rather than buffered for a subsequent read.

### 2.2 One-to-Many (`send_to`/`recv_from`) vs. Connected One-to-One (`connect`/`send`/`recv`)

- **Unconnected Mode**: After `bind`, `send_to(buf, &addr)` and `recv_from(&mut buf)` exchange datagrams with arbitrary remote socket addresses.
- **Connected Mode (`connect`)**: Although UDP is connectionless on the wire, calling `connect(addr)` associates the local socket with a specific remote peer address so `send` and `recv` target only that peer (and the OS filters out datagrams from unrelated peers).
- **Broadcast Permission (`set_broadcast`)**: Sending datagrams to a broadcast address requires explicitly enabling `SO_BROADCAST` via `set_broadcast(true)`.

## 3. Architecture & Operational Guardrails

| Hazard                                                       | Root Cause                                                                        | Guardrail                                                                                                                                         |
| ------------------------------------------------------------ | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Silent message corruption on large datagrams                 | Sizing `recv_from(&mut buf)` smaller than the protocol's maximum datagram payload | Size receive buffers to at least the protocol's maximum datagram size (or 65,535 bytes / MTU + framing margin) and validate payload length fields |
| Spoofed peer packets accepted on a point-to-point UDP client | Using `recv_from` without verifying `src` (or without calling `connect`)          | Call `connect(peer_addr)` for 1-to-1 protocols or explicitly validate the `SocketAddr` returned by `recv_from`                                    |
| `EACCES` errors when sending LAN discovery packets           | Attempting to `send_to` a broadcast address with `SO_BROADCAST` disabled          | Call `socket.set_broadcast(true)?` before transmitting broadcast datagrams                                                                        |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::net::UdpSocket` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/net/struct.UdpSocket.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent message corruption on large datagrams | Sizing `recv_from(&mut buf)` smaller than the protocol's maximum datagram payload | Size receive buffers to at least the protocol's maximum datagram size (or 65,535 bytes / MTU + framing margin) and validate payload length fields |
  | Spoofed peer packets accepted on a point-to-point UDP client | Using `recv_from` without verifying `src` (or without calling `connect`) | Call `connect(peer_addr)` for 1-to-1 protocols or explicitly validate the `SocketAddr` returned by `recv_from` |
  | `EACCES` errors when sending LAN discovery packets | Attempting to `send_to` a broadcast address with `SO_BROADCAST` disabled | Call `socket.set_broadcast(true)?` before transmitting broadcast datagrams |
