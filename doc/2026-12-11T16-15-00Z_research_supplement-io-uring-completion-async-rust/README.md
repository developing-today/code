# Research Supplement: Linux `io_uring` and Completion-Based Async I/O in Rust (Track D: D31-D33)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track D (D31 Linux io_uring submission/completion rings, D32 completion-based vs. readiness-based async Rust runtimes, D33 owned-buffer lifetime and cancellation safety)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

High-throughput local storage engines and relays on Linux spend substantial CPU in syscall overhead and blocking file I/O thread pools under `epoll`. This supplement evaluates `io_uring` and completion-based Rust runtimes for ID:

1. How does Linux `io_uring` amortize syscalls for both network sockets and true asynchronous local file I/O?
2. Why does Rust's standard `AsyncRead`/`AsyncWrite` (borrowed-buffer readiness model in `tokio`) clash with completion-based APIs like `io_uring` and Windows IOCP?
3. How do thread-per-core runtimes (`monoio`, `compio`) handle owned buffers and future cancellation safely?

## 2. Primary Source Findings

### 2.1 Linux `io_uring` Ring Architecture (D31)

`io_uring` replaces per-operation syscalls with two lock-free ring buffers shared between userspace and the Linux kernel: a Submission Queue (SQ) and a Completion Queue (CQ) (see [Efficient IO with io_uring](https://kernel.dk/io_uring.pdf) and [io-uring Crate Documentation](https://docs.rs/io-uring/latest/io_uring/)).

- **True async file I/O**: Unlike `epoll` (which always reports regular disk files as ready, forcing runtimes like `tokio` to offload disk I/O to blocking thread pools), `io_uring` submits `read`, `write`, `fsync`, and `openat` operations asynchronously through the same ring as network sockets.
- **Batched submission & registered buffers**: Multiple SQ entries submit in a single `io_uring_enter` syscall, and pre-registered fixed buffers avoid repeated kernel page-pinning overhead.

### 2.2 Readiness vs. Completion Async Runtimes in Rust (D32)

Rust's dominant async runtime `tokio` uses a work-stealing multi-threaded executor built around OS readiness notifications (`epoll`, `kqueue`, `wepoll`) and borrowed-slice traits (`AsyncRead::poll_read(&mut buf)`) (see [tokio-rs/tokio Repository](https://github.com/tokio-rs/tokio)).

Completion-based runtimes -- such as `monoio` (Linux `io_uring` + `epoll` fallback, thread-per-core) and `compio` (cross-platform `io_uring`, Windows IOCP, macOS `kqueue`) -- pass _buffer ownership_ into the I/O operation and return the buffer alongside the completion result `(BufResult<usize, B>)` (see [bytedance/monoio Repository](https://github.com/bytedance/monoio) and [compio-rs/compio Repository](https://github.com/compio-rs/compio)).

### 2.3 Cancellation Safety and Soundness (D33)

In Rust, dropping a `Future` cancels it synchronously. With readiness I/O (`epoll`), dropping a future simply stops polling -- the kernel never writes into the user's stack buffer after drop. With `io_uring` or IOCP, the kernel retains a DMA/pointer reference to the buffer until the asynchronous completion arrives.

- **Soundness rule**: Completion runtimes MUST own heap-allocated buffers (`Vec<u8>`, `BytesMut`) inside the runtime submission state so that if the user future is dropped early, the runtime keeps the buffer alive until the kernel posts the cancellation/completion CQE, preventing use-after-free memory corruption.

## 3. Comparative Summary

| Runtime / Model       | OS Backends                  | Scheduling Model                | Buffer Ownership                | Best Fit in ID                                         |
| --------------------- | ---------------------------- | ------------------------------- | ------------------------------- | ------------------------------------------------------ |
| `tokio` (Readiness)   | `epoll`, `kqueue`, IOCP(afd) | Work-stealing multi-threaded    | Borrowed `&mut [u8]`            | General CLI, HTTP/QUIC services, broad crate ecosystem |
| `monoio` (Completion) | Linux `io_uring` / `epoll`   | Thread-per-core (`!Send` tasks) | Owned `Buf` passed and returned | High-IOPS Linux relay/storage nodes                    |
| `compio` (Completion) | `io_uring`, IOCP, `kqueue`   | Thread-per-core / driver        | Owned `Buf` passed and returned | Cross-platform async disk + net engines                |

## 4. Design Takeaways for ID

1. **Keep `tokio` as the default ID ecosystem runtime**: Broad compatibility with `hyper`, `quinn`, `iroh`, and `tracing` outweighs raw syscall savings for most ID desktop and CLI workloads.
2. **Isolate `io_uring` behind a dedicated storage/worker boundary if needed**: If Linux relay disk throughput ever becomes bottlenecked by `spawn_blocking`, encapsulate `io_uring` inside a self-contained storage worker thread rather than rewriting the whole workspace around `!Send` futures.
3. **Never pass stack-borrowed buffers to completion APIs**: Any future `io_uring` integration must enforce owned heap buffers (`'static`) to preserve Rust memory safety on future drop.

## 5. References

1. [Efficient IO with io_uring (Jens Axboe)](https://kernel.dk/io_uring.pdf)
2. [io-uring Crate Documentation](https://docs.rs/io-uring/latest/io_uring/)
3. [tokio-rs/tokio Repository](https://github.com/tokio-rs/tokio)
4. [bytedance/monoio Repository](https://github.com/bytedance/monoio)
5. [compio-rs/compio Repository](https://github.com/compio-rs/compio)
   Completion-based runtimes -- such as `monoio` (Linux `io_uring` + `epoll` fallback, thread-per-core) and `compio` (cross-platform `io_uring`, Windows IOCP, macOS `kqueue`) -- pass _buffer ownership_ into the I/O operation and return the buffer alongside the completion result `(BufResult<usize, B>)` (see [bytedance/monoio Repository](https://github.com/bytedance/monoio) and [compio-rs/compio Repository](https://github.com/compio-rs/compio)).
   | Runtime / Model | OS Backends | Scheduling Model | Buffer Ownership | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | `tokio` (Readiness) | `epoll`, `kqueue`, IOCP(afd) | Work-stealing multi-threaded | Borrowed `&mut [u8]` | General CLI, HTTP/QUIC services, broad crate ecosystem |
   | `monoio` (Completion) | Linux `io_uring` / `epoll` | Thread-per-core (`!Send` tasks) | Owned `Buf` passed and returned | High-IOPS Linux relay/storage nodes |
   | `compio` (Completion) | `io_uring`, IOCP, `kqueue` | Thread-per-core / driver | Owned `Buf` passed and returned | Cross-platform async disk + net engines |
