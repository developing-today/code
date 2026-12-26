# Research Supplement: Rust `std::net::TcpStream` & `TcpListener` Socket Semantics

- **Batch**: `21513-b136` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D178`-`D180`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes connection establishment, half-close shutdown, handle duplication, Nagle control, and non-blocking I/O semantics from the official Rust standard library documentation for [`std::net::TcpStream`](https://doc.rust-lang.org/std/net/struct.TcpStream.html), [`std::net::TcpListener`](https://doc.rust-lang.org/beta/std/net/struct.TcpListener.html), and [`std/net/tcp.rs`](https://doc.rust-lang.org/src/std/net/tcp.rs.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `TcpListener::bind`, Ephemeral Ports & `incoming`

- **Multi-Address Fallback**: `TcpListener::bind<A: ToSocketAddrs>(addr: A)` tries each yielded socket address in order and returns the first listener that binds successfully; if all fail, it returns the error from the **last** attempted address.
- **Ephemeral Port Allocation**: Binding to port `0` requests an OS-assigned ephemeral port, which callers inspect via `TcpListener::local_addr()`.
- **Lifecycle & Acceptance**: `accept()` blocks until a connection arrives and yields `(TcpStream, SocketAddr)`. `incoming()` yields an iterator of `io::Result<TcpStream>` (never returning `None` on transient accept errors). Dropping `TcpListener` closes the underlying listening socket.

### 2.2 `TcpStream` Timeouts, Half-Close `shutdown`, `try_clone`, `TCP_NODELAY`, and Non-Blocking Mode

- **`connect_timeout`**: Unlike `connect`, `connect_timeout(addr: &SocketAddr, timeout: Duration)` takes a **single** `SocketAddr`, rejects a zero `Duration` with an error, and switches the socket into non-blocking mode internally while using an OS-specific wait mechanism rather than a single blocking syscall.
- **Read/Write Timeouts**: `set_read_timeout(Option<Duration>)` and `set_write_timeout(Option<Duration>)` clear timeouts on `None` (blocking indefinitely) and return `Err` if passed a zero `Duration`.
- **Half-Close `shutdown(Shutdown)` Platform Difference**: `shutdown(Shutdown::Read | Write | Both)` immediately terminates pending and future I/O on the specified half. Calling `shutdown` more than once is OS-dependent: **Linux returns `Ok(())` on the second call, whereas macOS returns `ErrorKind::NotConnected`**.
- **Shared Underlying Socket via `try_clone()`**: `TcpStream::try_clone()` (and `TcpListener::try_clone()`) duplicates the OS handle so two independently owned Rust values reference the same underlying socket; **socket options set on one handle (such as non-blocking mode, timeouts, or `TCP_NODELAY`) propagate to the other handle**.
- **`set_nodelay(true)` & `set_nonblocking(true)`**: `set_nodelay(true)` enables `TCP_NODELAY` (disabling Nagle buffering so small segments transmit immediately). `set_nonblocking(true)` makes read/write/accept calls return `io::ErrorKind::WouldBlock` when the socket is not ready, requiring readiness notification (e.g., OS poll/epoll/kqueue) rather than tight busy-spinning.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                                                | Guardrail                                                                                                                  |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| Cross-OS test failures on repeated `shutdown()`             | Assuming idempotent `Ok(())` on Linux holds on macOS (which returns `NotConnected`)                       | Treat `ErrorKind::NotConnected` from redundant `shutdown()` calls as benign, or guard half-close state with an atomic flag |
| Unexpected `InvalidInput` errors on zero timeouts           | Passing `Duration::ZERO` to `connect_timeout`, `set_read_timeout`, or `set_write_timeout`                 | Enforce non-zero `Duration` bounds (or `None` for blocking) before configuring socket timeouts                             |
| Surprising cross-thread option mutation after `try_clone()` | Changing `set_nonblocking` or timeouts on one cloned `TcpStream` handle while another thread reads/writes | Configure socket-wide options once before `try_clone()`, or coordinate option updates explicitly                           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::net::TcpStream` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/net/struct.TcpStream.html)
- [`std::net::TcpListener` -- Rust Standard Library Documentation](https://doc.rust-lang.org/beta/std/net/struct.TcpListener.html)
- [`library/std/src/net/tcp.rs` -- Rust Standard Library Source](https://doc.rust-lang.org/src/std/net/tcp.rs.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Cross-OS test failures on repeated `shutdown()` | Assuming idempotent `Ok(())` on Linux holds on macOS (which returns `NotConnected`) | Treat `ErrorKind::NotConnected` from redundant `shutdown()` calls as benign, or guard half-close state with an atomic flag |
  | Unexpected `InvalidInput` errors on zero timeouts | Passing `Duration::ZERO` to `connect_timeout`, `set_read_timeout`, or `set_write_timeout` | Enforce non-zero `Duration` bounds (or `None` for blocking) before configuring socket timeouts |
  | Surprising cross-thread option mutation after `try_clone()` | Changing `set_nonblocking` or timeouts on one cloned `TcpStream` handle while another thread reads/writes | Configure socket-wide options once before `try_clone()`, or coordinate option updates explicitly |
