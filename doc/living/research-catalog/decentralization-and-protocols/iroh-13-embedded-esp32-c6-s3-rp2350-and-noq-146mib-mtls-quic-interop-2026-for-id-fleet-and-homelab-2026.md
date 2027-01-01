# Iroh `1.3+` on Tiny Embedded Devices (`ESP32-S3`/`C5`/`C6` & `RP2350`) and `noq` `1.46 MiB` mTLS-QUIC Interop (2026) for `id`, Fleet, and Homelab

- **Category**: Decentralization & Protocols (`decentralization-and-protocols`, Research Library Lane 2)
- **Status**: `completed` (r2 deep-dive; strictly additive)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-03-31`
- **Batch**: `research-library-lane2-b208-v1`
- **Refs**: `#20785`

---

## Executive Summary

Between **July and November 2026**, `n0-computer` proved that full **`iroh 1.3+`** (mTLS-QUIC with Ed25519 raw public keys, relays, hole punching, and `irpc`) compiles from `crates.io` onto commodity **4 MiB flash ESP32** boards (`ESP32-S3`, `ESP32-C5`, `ESP32-C6`) and onto **Raspberry Pi Pico 2 (`RP2350`)** microcontrollers ([Iroh on tiny embedded devices](https://www.iroh.computer/blog/noq-on-an-esp32-c6), [iroh on Raspberry Pi Pico 2 RP2350](https://www.iroh.computer/blog/iroh-on-rp2350), [Raspberry Pi News](https://www.raspberrypi.com/news/iroh-comes-to-our-rp2350-microcontroller/)). Even more importantly for constrained 2 MiB flash IoT and internal device buses, `n0` demonstrated **`noq-interop`**—a stripped QUIC endpoint using `noq` + pure-software `rustls-rustcrypto` (no `ring`) with TLS 1.3 Raw Public Keys (Ed25519)—that shrinks the complete FreeRTOS + Wi-Fi + Rust firmware image from **3.73 MiB** down to **1.69 MiB** (default release) or **1.46 MiB** (size-optimized) while remaining wire-compatible with standard `crates.io` `iroh` clients via direct tickets.

For `developing-today/code`, **`id`**, **`Fleet`**, and Drew's **homelab** (specifically the custom 3-ESP32 Raft ATX power-control cluster), this unlocks end-to-end authenticated QUIC (`irpc` over `iroh` or `noq`) straight to bare-metal microcontrollers without managing X.509 CAs, VPN daemons, or inbound firewall pinholes—while clearly delineating where `std` + FreeRTOS + PSRAM are still required until a future `no_std` `iroh` runtime lands.

---

## 1. Architecture & Binary Size Trade-Offs: Full `iroh 1.3` vs. `noq` Leaf Interop

Iroh is structurally QUIC over TLS 1.3 configured with **Raw Public Keys (Ed25519)** for mutual authentication (mTLS), paired with an HTTPS relay stack, DNS `AddressLookup`, multipath, and a QUIC hole-punching extension. On microcontrollers, the HTTP/TLS relay stack and DNS resolver account for roughly **2 MiB** of flash overhead.

| Profile                                                      | Target Hardware                                                                     | Measured Firmware Size (incl. FreeRTOS + Wi-Fi)                                                                       | Crypto / Runtime Stack                                                                                  | Capabilities Retained                                                                   | Capabilities Dropped                                                           |
| :----------------------------------------------------------- | :---------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------- |
| **Full `iroh 1.3` + `irpc` + sensor** (`server-esp32-psram`) | `ESP32-S3` (4 MiB flash + PSRAM) or `ESP32-C5` (8 MiB flash / 8 MiB PSRAM, Wi-Fi 6) | **3.73 MiB** (echo) to **3.95 MiB** (`3,953,296 / 4,128,768` B = `95.75%` with `irpc` + DHT22)                        | `std` (ESP-IDF + FreeRTOS + `tokio`)                                                                    | Direct P2P, HTTPS relay fallback, NAT hole punching, `AddressLookup`, `irpc` typed RPCs | None (full `iroh` peer)                                                        |
| **Full `iroh 1.3` without PSRAM**                            | Bare `ESP32` (no PSRAM, 4 MiB flash)                                                | ~3.7 MiB                                                                                                              | `std` (ESP-IDF + FreeRTOS + `tokio`, tuned QUIC buffers)                                                | Local/direct mTLS-QUIC                                                                  | Relay must be disabled and QUIC buffers shrunk to avoid heap OOM               |
| **`noq` mTLS-QUIC leaf (`noq-interop`)**                     | `ESP32-C6` (4 MiB flash, Wi-Fi 6 / BT 5) or 2 MiB flash MCUs                        | **1.69 MiB** release (`1,772,608 / 4,128,768` B = `42.93%`); **1.46 MiB** size-optimized (~50% C OS/Wi-Fi, ~50% Rust) | `noq` + `rustls` TLS 1.3 + `rustls-rustcrypto` (no `ring`) + fixed UDP port                             | Full Ed25519 mTLS-QUIC wire interop with `crates.io` `iroh` clients via long tickets    | No HTTPS relay, no DNS `AddressLookup`, no multipath, no hole punching         |
| **Full `iroh` on `RP2350`** (`iroh-pico-examples`)           | Raspberry Pi Pico 2 / Pimoroni Presto (`RP2350` ARM Cortex-M33 + PSRAM + Wi-Fi)     | Fits in board flash + PSRAM heap                                                                                      | Custom `thumbv8m_main-none-espidf-eabi` (`os = "espidf"` Newlib + `pthread` glue on FreeRTOS) + `tokio` | Direct + home relay + persistent Ed25519 key in last 4096-byte flash sector             | Experimental ("hack" repo); single-core only; dual-core PSRAM atomics untested |

_Verification note_: All binary sizes, partition percentages, target triples, and architectural trade-offs above are verified directly from `n0-computer`'s July–October 2026 engineering posts and Raspberry Pi's November 6, 2026 announcement ([noq-on-an-esp32-c6](https://www.iroh.computer/blog/noq-on-an-esp32-c6), [an-iroh-powered-smart-fan](https://www.iroh.computer/blog/an-iroh-powered-smart-fan), [iroh-on-rp2350](https://www.iroh.computer/blog/iroh-on-rp2350), [raspberrypi.com](https://www.raspberrypi.com/news/iroh-comes-to-our-rp2350-microcontroller/)).

---

## 2. Key Engineering Patterns & Failure Modes

### 2.1 `noq-interop`: When to Drop Relays (and When Not To)

`n0` explicitly warns against stripping `iroh` down to `noq` for consumer/remote IoT devices: losing `AddressLookup`, relays, and hole punching sacrifices the core guarantee that a device stays reachable across Wi-Fi and cellular networks. However, `n0` highlights a strong **two-tier gateway architecture**:

- **Tier 1 (Leaf MCUs)**: Many cheap 2 MiB flash `noq` endpoints on a LAN or device-internal bus, listening on a fixed UDP port with Ed25519 Raw Public Keys (`RawKeyClientVerifier` + `RawKeyResolver`), reachable via static/local tickets with zero unencrypted plaintext traffic.
- **Tier 2 (Gateway / Management Node)**: One or two full-`iroh` nodes (e.g., an `ESP32-C5` with 8 MiB flash/PSRAM or a Linux/Talos host) bridging remote clients through relays and hole punching.
- **Expected interop quirk**: Because `noq-interop` omits the multipath and hole-punching QUIC extensions, standard `iroh` clients automatically fall back to single-path QUIC but emit non-fatal extension errors in `iroh` logs.

### 2.2 The `RP2350` `std` Trick and Hardware Constraints

Because `iroh` currently requires `std` + `tokio` (a native `no_std` port remains an unscheduled major project), `n0` ported `pico-std-rust` to the `RP2350` ARM Cortex-M33 cores using the custom target triple `thumbv8m_main-none-espidf-eabi`. Setting `os = "espidf"` tricks `rustc` into compiling its existing Unix `std` layer (Newlib + ESP-IDF `pthread` glue) over FreeRTOS ([iroh-on-rp2350](https://www.iroh.computer/blog/iroh-on-rp2350)). Operational constraints to plan around:

- **Flash key persistence**: Storing the Ed25519 endpoint secret key in the **last 4096-byte flash sector** keeps the Endpoint ID stable across reboots and firmware reflashes (cleared only via `picotool erase -f` on RP2350 or `espflash erase-flash` on ESP32).
- **PSRAM bus contention & concurrency**: On boards like the Pimoroni Presto where the ST7701 display framebuffer shares PSRAM over QMI, the dot clock must stay high enough to prevent vertical sync loss while leaving QMI bandwidth for `iroh` heap allocations; concurrent dual-core PSRAM atomics remain untested, so `iroh-pico-examples` pins execution to a single core.
- **ESP32 memory ceiling**: On 4 MiB flash `ESP32-S3` without PSRAM, leaving relays enabled triggers heap exhaustion during TLS/QUIC handshakes. Hardware selection for production embedded `iroh` should default to **8 MiB flash + 8 MiB PSRAM** (such as the Seeed Studio XIAO `ESP32-C5`, 240 MHz RISC-V, Wi-Fi 6).

### 2.3 `irpc` Schema Evolution on Microcontrollers

In `n0`'s July 2026 smart-fan reference build (`ESP32-S3` + DHT22 + Noctua PWM fan), remote control and telemetry run over **`irpc`** (`postcard`-encoded RPC over `iroh` QUIC streams) using append-only `#[rpc_requests]` enum variants so newer desktop/mobile clients remain wire-compatible with older flashed MCU firmware ([an-iroh-powered-smart-fan](https://www.iroh.computer/blog/an-iroh-powered-smart-fan)).

### 2.4 Cross-Platform, Wasm, and Android Implications

Because `iroh` provides first-party Rust, Swift, and Kotlin bindings ([Iroh as a VPN Alternative](https://www.iroh.computer/solutions/vpn)), an Android or desktop **`id`** app can dial an `ESP32-C5`/`S3` or `RP2350` directly by its 32-byte Ed25519 Endpoint ID without requiring Tailscale, WireGuard client apps, or cloud MQTT brokers—though browser/Wasm clients still require WebTransport/relay bridging when dialing raw UDP QUIC endpoints.

---

## 3. Concrete Relevance to `developing-today/code`, `id`, Fleet, and Homelab

1. **Homelab 3-ESP32 Raft ATX Power Control**: Using `noq-interop` (`1.46–1.69 MiB`) for encrypted LAN-only peer-to-peer Raft/control links between the 3 ESP32 ATX power nodes—and exposing 1 gateway node (or an `ESP32-C5` with 8 MiB flash/PSRAM) via full `iroh 1.3` + `irpc`—gives authenticated out-of-band power control from Drew's phone or workstation without opening inbound router ports or running a bespoke TLS CA.
2. **`id` & `Fleet` Edge Telemetry**: Standardizing on `irpc` over `iroh 1.3` across Linux hosts, Android clients, and `ESP32-C5` hardware sensors eliminates protocol translation layers (no MQTT-to-HTTP bridge) while keeping device identity cryptographically anchored in the last 4096-byte flash sector.
3. **Hardware BOM Floor**: Specify **>= 8 MiB flash + PSRAM** (`ESP32-C5` / `ESP32-S3`) for any new board intended to run full `iroh 1.3` + `irpc` + OTA updates (dual-slot OTA partitions require `2 x ~4 MiB`), reserving `noq-interop` for 4 MiB dual-OTA or 2 MiB single-slot leaf nodes.

---

## 4. Related Catalog Articles (Verified Siblings)

- [irpc 1.0 (Nov 2026): Stable `postcard`-over-QUIC Wire Format, Zero-Overhead Channels, and ESP32 Adoption](./irpc-10-nov-2026-stable-postcard-over-quic-wire-format-zero-overhead-in-process-channels-structured-rpcsenderror-and-iroh-blobs-0105-esp32-adoption-for-id-and-fleet-2026.md)
- [rustls 0.23–0.24 & ECH RFC 9849: PQ X25519MLKEM768, Split-Mode Buffering, and CRL CVEs for Iroh](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md)
- [NIST SP 800-232 Ascon (2025–2026): Lightweight AEAD128/Hash256, RustCrypto ESP32/Wasm vs. BLAKE3/ChaCha20](./nist-sp-800-232-ascon-2025-2026-lightweight-aead128-hash256-xof128-cxof128-v12-incompatibility-rustcrypto-esp32-wasm-and-vs-blake3-chacha20-for-id-and-fleet-2026.md)
- [Thread Group Tweed 1.0 & Wi-SUN FAN 1.1 Sub-GHz IPv6 Mesh vs. Zigbee, Meshtastic, and Iroh](./thread-group-tweed-10-dec-2026-and-wi-sun-fan-11-subghz-ipv6-mesh-wsbrd-ofdm-lfn-vs-zigbee-suzi-meshtastic-and-iroh-for-homelab-and-fleet-2026.md)
- [Tailscale 1.90–1.104 Peer Relays & `tsnet` vs. Headscale and Iroh Relays](./tailscale-190-to-1104-2025-2026-peer-relays-ga-derp-tsnet-ts-2026-013-vs-headscale-030-and-iroh-relays-for-fleet-and-id-2026.md)
- [Starter: RFC 10069 Multipath QUIC Path Status and Iroh Wi-Fi/Cellular Handoff for `id`](./starter-rfc-10069-multipath-quic-path-status-and-iroh-wifi-cellular-handoff-for-id-2026.md)
