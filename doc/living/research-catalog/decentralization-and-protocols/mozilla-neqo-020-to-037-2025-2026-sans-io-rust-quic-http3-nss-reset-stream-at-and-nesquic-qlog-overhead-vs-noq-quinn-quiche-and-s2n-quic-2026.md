# Mozilla `neqo` (`v0.20.0` → `v0.37.0`, 2025–2026): Sans-I/O Rust QUIC/HTTP/3, NSS Coupling, `RESET_STREAM_AT`, and ETH Nesquic QLOG Benchmarks vs. `noq`/`quinn`, `quiche`, `s2n-quic`, and `msquic`

- **Status**: Living Research Reference (Lane 2 — Decentralization & Protocols)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Batch**: `research-library-lane2-b101-v1`
- **Scope**: Mozilla's production Firefox QUIC/HTTP/3/QPACK Rust stack ([`mozilla/neqo`](https://github.com/mozilla/neqo)), its rapid `v0.20.0` → `v0.37.0` (December 3, 2026) evolution, NSS TLS backend trade-offs, client-only production posture, and independent 2026 **ETH Zurich Nesquic** continuous benchmarking (`noq` vs. `neqo` and QLOG measurement overhead) compared against `noq`/`quinn`, Cloudflare `tokio-quiche`, AWS `s2n-quic`, and Microsoft `msquic` for `developing-today/code` (`pkgs/id`, `fleet`, `iroh`, and Cloudflare/Nix builds).

## 1. Executive Summary & 2025–2026 Trajectory

[`mozilla/neqo`](https://github.com/mozilla/neqo) (MIT/Apache-2.0) is Mozilla's sans-I/O Rust implementation of QUIC (`RFC 9000`), HTTP/3 (`RFC 9114`), QPACK (`RFC 9204`), and WebTransport (`draft-02`+), shipping inside Firefox/Gecko via `netwerk/socket/neqo_glue`. Between November 2025 (`v0.20.0`) and December 3, 2026 (`v0.37.0`), `neqo` maintained an aggressive cadence of `17+` minor/patch releases led by Lars Eggert, Martin Thomson, Max Inden, and Dragana Damjanovic ([mozilla/neqo releases](https://github.com/mozilla/neqo/releases)), focusing on:

1. **Zero-Allocation Hot Paths & Kernel-Cycle Telemetry (`v0.37.0`, Dec 3, 2026)**: Eliminated allocations on the UDP send path (`#3948`), avoided map splitting when reading receive ranges (`#4444`), added `TxBuffer` transfer benchmarks (`#4440`), and expanded `perfcompare` CI to record kernel vs. user CPU cycles and packet drops (`#4442`, `#4443`, `#4447`), alongside shipping CycloneDX SBOMs (`v0.37.0.cyclonedx.json`).
2. **Protocol Conformance & DoS Hardening (`v0.30.1`–`v0.37.0`)**: Implemented QUIC **Reliable Resets (`RESET_STREAM_AT`)** (`#3754`), fair streams in MASQUE `connect-udp` sessions (`#4337`), immediate ACK of ECN CE-marked packets (`#4247`), strict `RFC 9114` repeated/increasing `GOAWAY` handling (`#4224`, `#4225`), rejection of `PATH_RESPONSE`/`HANDSHAKE_DONE` in 0-RTT packets (`#3775`), packet-number recovery bounds at `2^62 - 1` (`#4134`), and QPACK decoder send-buffer compaction (`#4163`).
3. **Independent 2026 Benchmarking (ETH Zurich Nesquic)**: The March–June 2026 ETH Zurich NSG thesis ([Continuous QUIC benchmarking with Nesquic](https://nsg.ee.ethz.ch/files/public/theses/2026-nesquic/thesis-1.pdf)) added `noq` and `neqo` (wrapped in Tokio) to an eBPF-instrumented benchmark suite, confirming both match peer QUIC libraries in throughput — while discovering that **enabling QLOG drops throughput by an average of `68.55%`** across all experiments.

For `developing-today/code`, `neqo` is a premier **protocol-conformance reference and browser-side interop oracle** (especially for Firefox HTTP/3, WebTransport, and `RESET_STREAM_AT` testing), **not** a replacement for `noq`/`quinn` in `iroh`/`pkgs/id` or `fleet` servers — due to its hard C-library dependency on Mozilla NSS and its explicit non-production server posture.

## 2. Architecture: Sans-I/O Crates & NSS Coupling

`neqo` splits the stack cleanly into modular sans-I/O Rust crates ([neqo-transport](https://lib.rs/gh/mozilla/neqo/neqo-transport), [neqo-http3](https://lib.rs/gh/mozilla/neqo/neqo-http3), [neqo-crypto](https://lib.rs/gh/mozilla/neqo/neqo-crypto)):

- **`neqo-transport` (~27K SLoC)**: QUIC state machine, congestion control, recovery, ECN, `RESET_STREAM_AT`, and `qlog` hooks.
- **`neqo-http3` (~16K SLoC) & `neqo-qpack`**: HTTP/3 framing, `GOAWAY`, MASQUE `connect-udp`, and WebTransport (`Http3Parameters`).
- **`neqo-crypto` (~4K SLoC)**: `bindgen`-generated FFI bindings to **Mozilla NSS / NSPR** (`libssl3.so` / `libssl3.dylib`).

### 2.1 Explicit Event & Timer Loop (No Built-in Async Runtime)

`neqo` owns neither sockets nor timers. Consumers drive `Http3Client` (or `Connection`) via:

- `process_input(dgram, now)` to ingest UDP packets.
- `process_output(now)` returning `Output::Datagram(dgram)` to send on a UDP socket, `Output::Callback(duration)` indicating when the caller must wake the state machine next, or `Output::None`.
- `next_event()` draining `Http3ClientEvent` / `Http3ServerEvent`.

This sans-I/O contract integrates cleanly into Firefox's C++/Rust `neqo_glue` event loop and deterministic simulation/fuzzing, though async Rust applications (like ETH's Nesquic harness) must write a Tokio adapter layer.

### 2.2 Hard Constraints & Failure Modes

1. **NSS/NSPR Build & Runtime Coupling**: Building `neqo` outside Firefox requires either a sufficiently new system `libssl3` (NSS) or compiling NSS/NSPR from source (`NSS_DIR`, `hg`, `gyp`, `ninja`, and runtime `LD_LIBRARY_PATH` / `DYLD_LIBRARY_PATH` unless `NSS_PREBUILT=1` is wired). This creates substantial Nix/cross-compilation/Android NDK friction compared to pure-Rust `rustls` (`aws-lc-rs`/`ring`) in `noq`/`quinn`, and makes `wasm32` targets impractical.
2. **Client-Only Production Posture**: Mozilla's README explicitly states _"Do not use the neqo server code in production"_ (`neqo-server` is unoptimized and omits live-deployment configuration knobs; it exists strictly to test the client).
3. **Breaking Pre-1.0 SemVer & Known Hot-Path Edges**: Every minor bump (`0.X.0`) carries breaking API changes synchronized with Firefox via `./mach vendor rust` and `./mach cargo vet`. Open late-2026 issues include `expire_datagram_queues` scanning all pending requests on WebTransport/HTTP/3 sessions ([mozilla/neqo#4373](https://github.com/mozilla/neqo/issues/4373)).

## 3. Benchmarks & Measurement Lessons (ETH Zurich Nesquic 2026)

In [Continuous QUIC benchmarking with Nesquic (ETH Zurich NSG, Mar–Jun 2026)](https://nsg.ee.ethz.ch/files/public/theses/2026-nesquic/thesis-1.pdf):

- **Throughput Parity**: Wrapping `neqo` in Tokio and benchmarking 50 Mbit transfers under unbounded and delay/impairment profiles showed `noq` and `neqo` performing on par with previously measured QUIC implementations.
- **QLOG Overhead Warning (`-68.55%`)**: Comparing identical library/experiment runs with and without QLOG enabled revealed an **average throughput drop of `68.55%`** across all experiments. Takeaway for `developing-today/code` (`iroh`, `fleet`, `noq` benchmarks): **never leave QLOG enabled during throughput or latency benchmarks**; collect performance telemetry via eBPF or lightweight counters (matching `neqo`'s own `perfcompare` approach) and reserve QLOG strictly for functional debugging (`qvis`).

## 4. Comparison Matrix: Rust & Production QUIC/HTTP/3 Stacks (Late 2026)

| Stack (Late-2026 State)                 | Language & I/O Model                             | TLS Backend                           | Production Role                               | Nix / Android / Wasm Fit                                  | Best Use in `developing-today/code`                                         |
| :-------------------------------------- | :----------------------------------------------- | :------------------------------------ | :-------------------------------------------- | :-------------------------------------------------------- | :-------------------------------------------------------------------------- |
| **Mozilla `neqo` `v0.37.0`** (Dec 2026) | Pure sans-I/O Rust (`process_input`/`output`)    | Mozilla **NSS** (C lib via `bindgen`) | **Client-only** (Firefox / Gecko)             | Poor for Cargo/Android/Wasm (NSS/NSPR build & dynlib)     | Protocol-conformance oracle & Firefox HTTP/3 / WebTransport interop testing |
| **`noq` / `quinn-rs`** (`iroh` 1.x)     | Sans-I/O `proto` + Tokio async wrapper           | `rustls` (pure Rust / `aws-lc-rs`)    | Full P2P, client & server (`iroh` 1.x)        | Excellent (Cargo, Nix, Android UniFFI, PQ X25519MLKEM768) | Primary QUIC transport for `pkgs/id`, `iroh`, and `fleet`                   |
| **Cloudflare `tokio-quiche` `0.23`**    | Sans-I/O Rust (`quiche`) + Tokio/H3 bridge       | BoringSSL (C/C++)                     | High-scale edge server & MASQUE proxy         | Moderate (BoringSSL CMake/Clang build)                    | Edge HTTP/3, MASQUE, and `h3i` / `qlog` replay testing against Cloudflare   |
| **AWS `s2n-quic` `1.93`**               | Async Rust (Tokio) + Kani formal proofs          | `s2n-tls` / `rustls`                  | Production client & server                    | Good (Rust-first; `s2n-tls` optional)                     | High-assurance server reference & Kani verification patterns                |
| **Microsoft `msquic` `v2.6`**           | C library (epoll / IOCP / DPDK / Windows kernel) | Schannel / OpenSSL                    | High-throughput C/C++/Windows server & client | Moderate (C ABI, Windows kernel SMB-over-QUIC)            | Windows-native or DPDK throughput baseline                                  |

## 5. Concrete Recommendations for `developing-today/code`

1. **Keep `noq` / `iroh` as Primary Transport**: Do not adopt `neqo` as a runtime dependency in `pkgs/id`, `fleet`, or Android builds — NSS/NSPR packaging overhead and client-only server support make `noq` (`rustls`) strictly superior for Cargo/Nix/mobile portability.
2. **Use `neqo-client` / `neqo-interop` as a CI Interop Oracle**: When testing `fleet` HTTP/3, MASQUE `connect-udp`, or `wtransport` WebTransport endpoints, run `neqo-client` in CI to catch Firefox-specific QPACK, `GOAWAY`, and `RESET_STREAM_AT` edge cases before users hit them in Firefox.
3. **Enforce Zero-QLOG Benchmarking Discipline**: Apply the ETH Zurich Nesquic finding (`-68.55%` QLOG throughput penalty) across all `iroh`/`noq`/`fleet` transport benchmarks — disable QLOG in perf jobs and measure via eBPF/kernel counters.

## 6. Related Catalog Entries (Verified Siblings)

- [`quinn-rs` QUIC `proto` Transport for `iroh` and HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
- [`noq` QUIC and `iroh-blobs` 1.0 Modular P2P Transport Refresh](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
- [`tokio-quiche` 0.23, `h3i` QLOG Replay, `quiche` H3 Bridge, and ANRW'26 Cooperative Multipath MASQUE Scheduling](./tokio-quiche-023-h3i-qlog-replay-quiche-h3-bridge-and-anrw26-cooperative-multipath-masque-scheduling-2026.md)
- [AWS `s2n-quic` 1.93 (2025–2026): Rust QUIC, Kani Formal Verification, and Dec 2026 DoS Advisories](./aws-s2n-quic-193-2025-2026-rust-quic-kani-formal-verification-and-dec-2026-dos-advisories-2026.md)
- [`msquic` v2.5–v2.6 (2025–2026): Cross-Platform C QUIC, Windows Kernel SMB-over-QUIC, and NOMS 2026 DPDK](./msquic-v25-to-v26-2025-2026-cross-platform-c-quic-windows-kernel-smb-over-quic-and-noms-2026-dpdk-2026.md)
- [WebTransport HTTP/3 Draft-17, Safari 26.4, MoQT Draft-23 vs. WHIP RFC 9725](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)

## 7. Primary Sources (Verified 2026-12-26)

| Source                                       | Verified Details                                                                                                                  | URL                                                                                        |
| :------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------- |
| `mozilla/neqo` Releases                      | `v0.37.0` (Dec 3, 2026: `#3948`, `#4337`, `#4440`–`#4447`), `v0.35.0`–`v0.36.0` (Nov 2026), `v0.30.1` (`#3754` `RESET_STREAM_AT`) | https://github.com/mozilla/neqo/releases                                                   |
| `mozilla/neqo` Repository                    | Architecture, NSS/NSPR build requirements, client-only warning, Firefox `neqo_glue` / `cargo vet` release flow                    | https://github.com/mozilla/neqo                                                            |
| Lib.rs `neqo-http3`                          | `0.37.0` (Dec 3, 2026), sans-I/O `process_input`/`process_output`, RFC 9114/9204, WebTransport                                    | https://lib.rs/gh/mozilla/neqo/neqo-http3                                                  |
| Lib.rs `neqo-transport` & `neqo-crypto`      | `0.36.0` / `0.34.0`, SLoC, `bindgen` NSS coupling, `QLOG`/`SSLKEYLOGFILE` debugging                                               | https://lib.rs/gh/mozilla/neqo/neqo-transport , https://lib.rs/gh/mozilla/neqo/neqo-crypto |
| `mozilla/neqo#4373` (Nov 12, 2026)           | `expire_datagram_queues` scanning all pending requests on HTTP/3 / WebTransport                                                   | https://github.com/mozilla/neqo/issues/4373                                                |
| ETH Zurich NSG Nesquic Thesis (Mar–Jun 2026) | Continuous eBPF QUIC benchmarking (`noq` & `neqo` parity; `-68.55%` average throughput drop with QLOG enabled)                    | https://nsg.ee.ethz.ch/files/public/theses/2026-nesquic/thesis-1.pdf                       |
