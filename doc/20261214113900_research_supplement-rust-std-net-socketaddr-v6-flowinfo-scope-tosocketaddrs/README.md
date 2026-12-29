# Research Supplement: Rust `std::net::SocketAddr`, `SocketAddrV6` & `ToSocketAddrs`

- **Batch**: `21513-b156` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D205`-`D207`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Rust's standard library documentation for [`std::net::SocketAddr`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html), [`std::net::SocketAddrV6`](https://doc.rust-lang.org/std/net/struct.SocketAddrV6.html), [`std::net::ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html), and [`std::net`](https://doc.rust-lang.org/std/net/index.html), focusing on portable representation, IPv6 metadata fields, blocking DNS resolution, and multi-address bind/connect behavior.

## 2. Portable Enum Representation and IPv6 Fields (`D205`)

- **Portable `repr(Rust)` enum**: `SocketAddr` is `pub enum SocketAddr { V4(SocketAddrV4), V6(SocketAddrV6) }`. It is explicitly a portable abstraction rather than the OS `sockaddr_in` / `sockaddr_in6` C struct; its memory layout is unspecified and MUST NOT be transmuted across FFI boundaries.
- **IPv6 `flowinfo` and `scope_id`**: `SocketAddrV6` stores an `Ipv6Addr`, a `u16` port, a `u32` `flowinfo`, and a `u32` `scope_id` (interface index required for link-local `fe80::/10` addresses). Constructing a `SocketAddr::new(IpAddr::V6(ip), port)` zeroes `flowinfo` and `scope_id`; use `SocketAddrV6::new(ip, port, flowinfo, scope_id)` when preserving link-local scope or flow labels.
- **Const constructors and accessors**: `SocketAddr::new`, `ip()`, `port()`, and `set_ip()` are `const fn`, allowing compile-time socket address constants.

## 3. `ToSocketAddrs` Resolution and Blocking Semantics (`D206`)

`ToSocketAddrs::to_socket_addrs(&self) -> io::Result<Self::Iter>` converts values into an iterator of `SocketAddr`:

- **Zero-DNS implementations**: `SocketAddr`, `SocketAddrV4`, `SocketAddrV6`, `(IpAddr, u16)`, `(Ipv4Addr, u16)`, `(Ipv6Addr, u16)`, and `&[SocketAddr]` resolve trivially without OS DNS lookups.
- **Hostname `&str` / `(&str, u16)`**: Strings must either parse as `SocketAddr` (`FromStr`) or match `<host_name>:<port>` (missing ports return `io::ErrorKind::InvalidInput`). Resolving hostnames invokes OS resolution and **may block the current thread** -- hazardous if called directly on an async executor worker thread.
- **Empty iterators & non-IP filtering**: OS-returned non-IP addresses are silently ignored, and a successful `Ok(iter)` may still yield zero `SocketAddr` items.

## 4. Multi-Address Iteration and OS Inheritance Defaults (`D207`)

- **Sequential fallback**: APIs such as `TcpListener::bind<A: ToSocketAddrs>` try each yielded `SocketAddr` in order until one succeeds; if all fail, only the error from the **last** attempted address is returned.
- **Ephemeral port `0`**: Binding with port `0` requests an OS-assigned port, retrievable via `local_addr()`.
- **Non-inheritable sockets by default**: `std::net` disables socket inheritance into child processes where supported (e.g., `CLOEXEC` on Unix, `HANDLE_FLAG_INHERIT` cleared on Windows).

## 5. Actionable Engineering & Lint Takeaways

1. **Never call `ToSocketAddrs` on hostnames inside async runtime threads**: Parse numeric literals with `SocketAddr::from_str` or offload hostname resolution to a blocking pool / async DNS resolver.
2. **Preserve `SocketAddrV6::scope_id()` when handling link-local IPv6 peers**: Do not round-trip through `(addr.ip(), addr.port())` if link-local interfaces are in scope.
3. **Log all candidate addresses when `bind`/`connect` fails on a multi-address slice or hostname**: `std::net` returns only the final address's `io::Error`.

## 6. References

- [Rust Standard Library: `std::net::SocketAddr`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html)
- [Rust Standard Library: `std::net::SocketAddrV6`](https://doc.rust-lang.org/std/net/struct.SocketAddrV6.html)
- [Rust Standard Library: `std::net::ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html)
- [Rust Standard Library: `std::net` Module Overview](https://doc.rust-lang.org/std/net/index.html)
