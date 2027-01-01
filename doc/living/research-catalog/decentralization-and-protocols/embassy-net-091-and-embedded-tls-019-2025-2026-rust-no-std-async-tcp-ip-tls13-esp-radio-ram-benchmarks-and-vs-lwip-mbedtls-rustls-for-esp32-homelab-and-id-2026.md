# `embassy-net` 0.9.1 & `embedded-tls` 0.19 (2025–2026): Rust `no_std` Async TCP/IP, TLS 1.3, `esp-radio` Transition, Static RAM Benchmarks, and Evaluation vs. `lwIP`/`mbedtls-rs`/`rustls` for ESP32, Homelab & `id`

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Batch**: `research-library-lane2-b215-v1`
- **Status**: `r2` deep-dive research article (strictly additive; `Refs #20785`)
- **Date**: 2026-12-31
- **Repository Baseline**: `developing-today/code` (`origin/main` @ `ae3f4ec5cb76a724e44c3050cb4b13d6dc04f0c9`)

## Executive Summary

Pairing **`embassy-net` (`0.9.1`)** with **`embedded-tls` (`0.19.0`)** gives bare-metal Rust microcontrollers (`ESP32-C3`/`C6`/`S3`, `RP2350`, `STM32`) a fully `no_std`, `no_alloc`, cooperative-async TCP/IP + TLS 1.3 stack that compiles cleanly with zero RTOS task-stack bloat.

Three 2026 shifts make this stack directly actionable for Drew's homelab embedded nodes (such as custom 3-ESP32 Raft ATX power-control hardware) and `developing-today/code` edge/IoT telemetry:

1. **Decoupled Driver Architecture & Espressif `esp-radio` Cutover**: `embassy-net 0.9.1` (Apr 16, 2026; [Docs.rs](https://docs.rs/crate/embassy-net/latest)) wraps `smoltcp` behind `embassy-net-driver` / `embassy-net-driver-channel` so hardware drivers survive major stack upgrades. In June 2026, Espressif removed direct `smoltcp` `Device` impls from `esp-hal` ([`esp-rs/esp-hal#3825`](https://github.com/esp-rs/esp-hal/issues/3825)) and consolidated Wi-Fi into `esp-radio` (`0.18`) + `esp-rtos` (`0.3`) + `embassy-executor` (`0.10`) on Rust Edition 2024 ([Derek Molloy, Jun 28, 2026](https://derekmolloy.ie/an-async-wi-fi-web-server-on-the-esp32-c3-with-embassy-and-no_std-rust-9/)).
2. **77.2% Static RAM Reduction vs. FreeRTOS-C + `lwIP`**: Per-symbol static memory attribution published in October 2026 ([arXiv:2610.21064](https://arxiv.org/pdf/2610.21064)) measured a full Ethernet + DHCP + MQTT stack on a 64 KB SRAM target: FreeRTOS-C + `lwIP` left only **`1,760` bytes** free, whereas Embassy-Rust retained **`50,968` bytes** free (**29×** more headroom; **`49,208` bytes / `77.2%` RAM reduction**).
3. **Clear Embedded TLS Selection Boundary**: `embedded-tls v0.19.0` ([Lib.rs](https://lib.rs/network-programming?sort=popular.atom)) delivers `no_std`, `no_alloc` TLS 1.3 even on targets lacking `alloc::sync::Arc` atomics (where `rustls`'s raw-buffered API fails), while `mbedtls-rs 0.2.0` fills the gap when legacy TLS 1.2 + RSA/ECDHE or full X.509 DNS-name/validity-date chain verification against third-party cloud APIs is required ([`crystal-shim` TLS Provider Design](https://github.com/micthiesen/crystal-shim/blob/main/docs/design/tls-provider.md)).

---

## 1. `embassy-net` Architecture & 2025–2026 Release Trajectory

`embassy-net` reached **`0.9.1`** on April 16, 2026 following a steady cadence (`0.6.0` Jan 2025 → `0.7.0` May 2025 → `0.7.1` Aug 2025 → `0.8.0` Jan 2026 → `0.9.0` Mar 2026 → `0.9.1` Apr 2026; [Docs.rs](https://docs.rs/crate/embassy-net/latest)).

### Architectural Design

- **Built on `smoltcp`, Zero Heap**: `embassy-net` manages `smoltcp` socket sets, packet buffers, and timers statically (see [smoltcp 0.13–0.14 Rust `no_std` Userspace TCP/IP](./smoltcp-013-to-014-2025-2026-rust-no-std-userspace-tcp-ip-tso-rfc-cubic-reno-pause-synack-and-rootless-overlay-tunneling-for-iroh-gotatun-libkrun-esp32-and-id-2026.md)). It supports IPv4, IPv6, Ethernet and bare-IP mediums, TCP, UDP, DNS, DHCPv4, and multicast, exposing `embedded-io-async` traits on TCP sockets.
- **Driver ABI Stability (`embassy-net-driver`)**: Hardware drivers depend only on `embassy-net-driver` or `embassy-net-driver-channel`—never on `embassy-net` directly—so `esp-radio`, `cyw43` (Pico W), `embassy-usb` (CDC NCM), `embassy-stm32`, `embassy-net-wiznet` (W5100S/W5500 SPI Ethernet), `embassy-net-esp-hosted`, and `embassy-nrf` (IEEE 802.15.4) avoid lockstep major-version breakage.
- **Cooperative Packet Pump**: A single divergent background task (`net_task(runner) -> !`) drives the `embassy-net` runner cooperatively on any async executor using an `embassy-time` driver. Because tasks only yield at `.await`, there are no preemptive data races, though any CPU-bound loop (such as un-yielded software crypto) can starve packet servicing if not chunked or hardware-accelerated.

### 2026 ESP32 Stack Pinning (`esp-hal` + `esp-radio`)

- **Removal of Direct `smoltcp` Impls**: On June 15, 2026, `esp-hal` closed [`#3825`](https://github.com/esp-rs/esp-hal/issues/3825) by removing direct `smoltcp::phy::Device` implementations, consolidating ESP32 networking around `embassy-net-driver` and `esp-radio`.
- **Verified 2026 Baseline (Rust Edition 2024, MSRV `1.88`)**: `esp-hal ~1.1`, `esp-radio 0.18`, `esp-rtos 0.3`, `embassy-executor 0.10`, `embassy-net 0.9.1`, `embassy-time 0.5` ([Derek Molloy, Jun 28, 2026](https://derekmolloy.ie/an-async-wi-fi-web-server-on-the-esp32-c3-with-embassy-and-no_std-rust-9/)).
- **Target Triple Selection**: RISC-V chips (`ESP32-C3` → `riscv32imc-unknown-none-elf`; `ESP32-C6`/`H2` with hardware atomics → `riscv32imac-unknown-none-elf`) build with standard `rustup`/LLVM toolchains, whereas legacy Xtensa ESP32/S3 boards still require `espup`.

---

## 2. Empirical Static Memory Benchmarks: Embassy-Rust vs. FreeRTOS-C + `lwIP`

An October 2026 per-symbol SRAM study ([arXiv:2610.21064](https://arxiv.org/pdf/2610.21064)) tracked cumulative static RAM across milestones M00 through M07 (baseline boot through Ethernet + DHCP + full MQTT) on a 64 KB SRAM microcontroller:

| Milestone                                         | FreeRTOS-C + `lwIP`             | Embassy-Rust + `embassy-net` | Delta / Ratio                                                   |
| :------------------------------------------------ | :------------------------------ | :--------------------------- | :-------------------------------------------------------------- |
| **M00 (Baseline Boot)**                           | `6,928` B                       | `556` B                      | **12.5×** smaller in Embassy                                    |
| **M00 → M04 (Pre-Ethernet Peripherals)**          | `12,652` B (`+5,724` B)         | `1,488` B (`+932` B)         | No per-task FreeRTOS stacks (min `512` B each) or queue handles |
| **M04 → M05 (Ethernet + DHCP Subsystem)**         | `+38,620` B (`lwIP` pool table) | `+7,936` B                   | **4.9×** smaller network stack delta                            |
| **M07 (Full MQTT Stack, Free Headroom on 64 KB)** | `1,760` B free                  | `50,968` B free              | **`49,208` B (`77.2%`) RAM saved**; **29×** more free headroom  |

**Takeaway**: Static coroutine state-machines eliminate the fixed stack-per-peripheral tax of FreeRTOS and the coarse pool-table tax of `lwIP`. On ESP32-C6/S3 (~400–512 KB SRAM), those savings leave ample headroom for TLS 1.3 record buffers, Raft state logs, or Iroh/QUIC framing (see [Iroh 1.3 Embedded ESP32-C6/S3/RP2350 & `noq`](./iroh-13-embedded-esp32-c6-s3-rp2350-and-noq-146mib-mtls-quic-interop-2026-for-id-fleet-and-homelab-2026.md) and [iRPC 1.0 `postcard` over QUIC on ESP32](./irpc-10-nov-2026-stable-postcard-over-quic-wire-format-zero-overhead-in-process-channels-structured-rpcsenderror-and-iroh-blobs-0105-esp32-adoption-for-id-and-fleet-2026.md)).

---

## 3. Embedded TLS Trade-Offs: `embedded-tls` vs. `mbedtls-rs` vs. `rustls`

| Library                                                                                                                                                                                                                            | Footprint & `no_std` Fit                                                                                     | Protocol & Crypto Scope                                                                              | Key Failure Mode / Limitation                                                                                                                            | Best Fit                                                                                                                        |
| :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------ |
| **`embedded-tls` `v0.19.0`** ([Lib.rs](https://lib.rs/network-programming?sort=popular.atom); [c410-f3r ESP32 writeup](https://c410-f3r.github.io/thoughts/securely-sending-dht22-sensor-data-from-an-esp32-board-to-postgresql/)) | Pure Rust, `no_std`, **`no_alloc`**; native `embedded-io-async` (`embassy-net`) + `tokio`                    | **TLS 1.3** client (AES-128-GCM-SHA256, etc.); caller supplies static RX/TX record buffers           | Still maturing; TLS 1.3-only; careful buffer sizing required (16 KB max TLS record vs. fragmented small buffers) and limited legacy X.509/RSA edge cases | Homelab LAN/TLS 1.3 endpoints, ESP32-to-PostgreSQL/NATS/internal APIs, chips without `Arc` atomics (`ESP32-C3` `riscv32imc`)    |
| **`mbedtls-rs` `0.2.0`** ([`crystal-shim` design](https://github.com/micthiesen/crystal-shim/blob/main/docs/design/tls-provider.md))                                                                                               | `no_std` for `riscv32imac-unknown-none-elf`; wraps Mbed TLS via `edge-nal 0.7.0` + `embedded-io-async 0.7.0` | **TLS 1.2 + TLS 1.3**, full X.509 chain, DNS-name, and validity-date checks, RSA/RSA-PSS/ECDHE/P-256 | C FFI / larger flash & RAM footprint than pure-Rust `embedded-tls`; requires cross-compiled C toolchain                                                  | Third-party cloud SaaS endpoints (e.g., Pushover, webhooks) requiring strict public CA chain validation or TLS 1.2/RSA fallback |
| **`rustls` `0.23`–`0.24`** (see [rustls 0.23–0.24 & ECH](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md))                          | Requires `alloc` + `alloc::sync::Arc` atomics                                                                | Full TLS 1.2/1.3, PQ `X25519MLKEM768`, ECH, pluggable `CryptoProvider`                               | Fails on non-atomic `no_std` targets (`ESP32-C3` `riscv32imc` without `portable-atomic` shims) and carries heavier RAM/flash cost                        | Linux/Android/Wasm/desktop nodes (`id`, `fleet`, `launchpad`), not 32-bit `no_alloc` MCUs                                       |

---

## 4. Concrete Relevance to Drew's Homelab & `developing-today/code`

1. **3-ESP32 Raft ATX Power-Control Cluster**: Standardize on **ESP32-C6 (`riscv32imac-unknown-none-elf`)** with **`esp-hal ~1.1` + `esp-radio 0.18` + `embassy-net 0.9.1` + `embedded-tls 0.19`**. Using `ESP32-C6` avoids Xtensa `espup` toolchains, provides native RISC-V atomics, and pairs cleanly with pinned internal TLS 1.3 mTLS/PSK channels (or lightweight `Ascon` framing for local links; see [NIST SP 800-232 Ascon on ESP32](./nist-sp-800-232-ascon-2025-2026-lightweight-aead128-hash256-xof128-cxof128-v12-incompatibility-rustcrypto-esp32-wasm-and-vs-blake3-chacha20-for-id-and-fleet-2026.md)) alongside minimal Raft consensus state (see [OpenRaft 0.9–0.10.2 & CRDT Boundary](./openraft-09-to-0102-nov-2026-rust-2024-pluggable-runtimes-pre-vote-jepsen-ci-hiqlite-and-crdt-boundary-for-fleet-and-id-2026.md)).
2. **Wired Rack Fallback via `embassy-net-wiznet` (W5500)**: Because `embassy-net` decouples the stack from `embassy-net-driver`, the exact same async Raft/TLS application logic can swap `esp-radio` Wi-Fi for SPI Ethernet (`W5500`) on rack-mounted power controllers without touching protocol code.
3. **Avoid `embedded-tls` Cooperative Starvation**: Keep `net_task` polling responsive during TLS 1.3 handshakes by using ESP32 hardware AES/SHA/ECC acceleration where exposed and budgeting explicit static RX/TX buffers per socket (`16 KB` if talking to servers that emit full-sized TLS records).

---

## References

- [`embassy-net` 0.9.1 Documentation & Release History (Docs.rs, Apr 16, 2026)](https://docs.rs/crate/embassy-net/latest)
- [`esp-rs/esp-hal#3825`: Removal of Direct `smoltcp` Impls & `esp-radio` Transition (Jun 15, 2026)](https://github.com/esp-rs/esp-hal/issues/3825)
- [An Async Wi-Fi Web Server on the ESP32-C3 with Embassy and `no_std` Rust (`esp-hal ~1.1`, `esp-radio 0.18`, `embassy-net 0.9.1`) (Derek Molloy, Jun 28, 2026)](https://derekmolloy.ie/an-async-wi-fi-web-server-on-the-esp32-c3-with-embassy-and-no_std-rust-9/)
- [Per-Symbol Attribution of Static Memory in FreeRTOS-C and Embassy-Rust (`arXiv:2610.21064`, Oct 2026)](https://arxiv.org/pdf/2610.21064)
- [`embedded-tls` `v0.19.0` Crate Listing (Lib.rs)](https://lib.rs/network-programming?sort=popular.atom)
- [Securely Sending DHT22 Sensor Data from an ESP32 Board to PostgreSQL with `embedded-tls` & Embassy (`c410-f3r`)](https://c410-f3r.github.io/thoughts/securely-sending-dht22-sensor-data-from-an-esp32-board-to-postgresql/)
- [`crystal-shim` TLS Provider Design — `mbedtls-rs 0.2.0` + `edge-nal 0.7.0` on `riscv32imac-unknown-none-elf` (GitHub)](https://github.com/micthiesen/crystal-shim/blob/main/docs/design/tls-provider.md)
