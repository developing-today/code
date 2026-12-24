# Microsoft MsQuic (`v2.5`–`v2.6`, 2025–2026): Cross-Platform C QUIC, Windows Kernel `msquic.sys`, SMB over QUIC & IEEE NOMS 2026 DPDK Study

- **Slug**: `msquic-v25-to-v26-2025-2026`
- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Batch**: `lane2-b046` (`research-library-lane2-b046-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [MsQuic `v2.6` vs. AWS `s2n-quic`, `quinn-rs` & `cloudflare/quiche` for `fleet` & Iroh](./msquic-v26-vs-aws-s2n-quic-quinn-rs-and-quiche-for-fleet-and-iroh-2026.md)
  - [AWS `s2n-quic` (`1.93.0`, 2025–2026)](./aws-s2n-quic-193-2025-2026-rust-quic-kani-formal-verification-and-dec-2026-dos-advisories-2026.md)

## 1. Executive Summary & Release Cadence (2025–2026)

**MsQuic** (`microsoft/msquic`) is Microsoft's MIT-licensed, cross-platform C/C++ implementation of IETF QUIC (RFC 9000 / QUIC v2), powering Windows HTTP/3, **SMB over QUIC**, `.NET System.Net.Quic`, and Xbox/GDK networking ([MsQuic Wikipedia](https://en.wikipedia.org/wiki/MsQuic), [`msquic.h`](https://github.com/microsoft/msquic/blob/main/src/inc/msquic.h)).

Per Microsoft's official release lifecycle, **`v2.5`** shipped May 16, 2025 (supported through **September 1, 2027**, with `v2.5.4` in Aug 2025), and **`v2.6`** shipped **August 12, 2026** (active branch `release/2.6` receiving fixes through Nov/Dec 2026, including TLS keying material export `#6134` and certificate completion guards `#6445`/`#6472`) ([`msquic/docs/Release.md`](https://github.com/microsoft/msquic/blob/main/docs/Release.md), [MsQuic Issue #6472](https://github.com/microsoft/msquic/issues/6472)).

## 2. Architecture: Dual-Layer Datapath & Kernel vs. User Mode

- **Platform Datapath Abstraction**: MsQuic cleanly separates its core QUIC state machine (~50k LOC shared core) from a pluggable OS platform/datapath layer (UDP sockets, RIO/IOCP on Windows, epoll/io_uring on Linux, kqueue on macOS, plus experimental XDP/DPDK datapaths) ([IEEE NOMS 2026 Paper](https://pure.mpg.de/rest/items/item_3705384_3/component/file_3705385/content)).
- **Windows Kernel Mode (`msquic.sys`) vs. User Mode (`msquic.dll` / `libmsquic`)**:
  - `msquic.sys` enables native kernel HTTP/3 and SMB over QUIC on Windows Server/Client, using **Schannel** for TLS 1.3 — which **does not support 0-RTT** in kernel mode ([MsQuic Wikipedia](https://en.wikipedia.org/wiki/MsQuic)).
  - User-mode `msquic.dll` / Linux `libmsquic` supports **0-RTT** and rich telemetry (`QUIC_PERF_COUNTER_*` for handshake failures, stateless resets, path validation, and worker queue depth) ([`msquic.h`](https://github.com/microsoft/msquic/blob/main/src/inc/msquic.h)).
- **Max-Throughput Profile**: Dedicates separate threads to the UDP datapath and QUIC protocol logic to maximize single-connection and multi-connection throughput.

## 3. Benchmarks & IEEE NOMS 2026 Kernel-Bypass Evaluation

In **IEEE NOMS 2026** (_"Kernel Bypass Surgery: A Viable Procedure for Maximizing QUIC Bandwidth?"_), researchers integrated **DPDK** as a custom platform datapath into **MsQuic `v2.4.8`**, LSQUIC, `quiche`, and `picoquic` to quantify whether user-space kernel bypass solves QUIC's UDP packet-I/O overhead ([IEEE NOMS 2026 Paper](https://pure.mpg.de/rest/items/item_3705384_3/component/file_3705385/content)):

- **Architectural Finding**: MsQuic's platform datapath abstraction made plugging in DPDK cleaner than monolithic stacks, **but** tight coupling to MsQuic's internal datapath API means upstream MsQuic upgrades can break custom DPDK/bypass datapaths.
- **Operational Trade-Off**: Active-polling DPDK and MsQuic's dedicated multithreading improve high-bandwidth packet throughput at the cost of burning dedicated CPU cores (making standard `pidstat` CPU accounting non-comparable and overkill for typical <10 Gbps workloads where UDP GSO/GRO suffices).

## 4. Failure Modes & Operational Pitfalls

1. **C Memory-Safety Surface**: Unlike pure-Rust `quinn` or Kani-verified `s2n-quic`, MsQuic is written in C/C++; lifecycle race conditions (such as certificate completion racing with crypto cleanup, tracked in `#6445`/`#6472`) carry memory-safety risk and require prompt branch backports.
2. **Linux Packaging Friction**: While bundled with `.NET` on Windows, Linux deployments must install `libmsquic` separately (and coordinate OpenSSL/QuicTLS TLS provider builds).
3. **Kernel 0-RTT Asymmetry**: Windows kernel-mode consumers (`msquic.sys` via Schannel) cannot use 0-RTT session resumption.

## 5. Cross-Platform, Wasm & Android Implications

- **Desktop/Server/Console**: Strongest when interoperating with Windows Server (SMB over QUIC), `.NET` services, or Xbox/GDK; supported on Linux and macOS via `libmsquic`.
- **Wasm / Android**: Not a browser/Wasm target; on Rust/Android stacks, pure-Rust `quinn` (used by Iroh) avoids C FFI and OpenSSL/Schannel build complexity.

## 6. Concrete Relevance to `developing-today/code`

- **Homelab / Windows Interop**: MsQuic is the right reference when evaluating **SMB over QUIC** for encrypted remote Windows/homelab file access over UDP 443 without a VPN.
- **Rust Services (`id`, `fleet`, Iroh)**: Keep pure-Rust **`quinn`** (Iroh) or **`s2n-quic`** / **`cloudflare/quiche`** for Rust-native services rather than wrapping C `libmsquic` via FFI.

## 7. Primary Citations

- [`microsoft/msquic` — `docs/Release.md` (`v2.5` & `v2.6` lifecycle)](https://github.com/microsoft/msquic/blob/main/docs/Release.md)
- [`microsoft/msquic` — `src/inc/msquic.h` (API & perf counters, keying material export `#6134`)](https://github.com/microsoft/msquic/blob/main/src/inc/msquic.h)
- [`microsoft/msquic` Issue #6472 — `release/2.6` Backport Tracking (Nov 10, 2026)](https://github.com/microsoft/msquic/issues/6472)
- [IEEE NOMS 2026 — _Kernel Bypass Surgery: A Viable Procedure for Maximizing QUIC Bandwidth?_](https://pure.mpg.de/rest/items/item_3705384_3/component/file_3705385/content)
- [MsQuic — Wikipedia (`v2.5.4`, `msquic.sys` vs. `msquic.dll`, Schannel 0-RTT)](https://en.wikipedia.org/wiki/MsQuic)
