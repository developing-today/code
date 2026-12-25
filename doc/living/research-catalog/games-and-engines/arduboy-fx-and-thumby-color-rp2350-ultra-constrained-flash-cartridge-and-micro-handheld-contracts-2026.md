# Arduboy FX / FX-C & Thumby Color (RP2350): Ultra-Constrained Flash-Cartridge and Micro-Handheld Contracts for ROC Arcade

- **Catalog Lane**: Research Library Lane 1 — Games & Engines
- **Batch / Series**: `lane1-b074` (`research-library-lane1-b074-v1`)
- **Last Verified**: 2026-12-24
- **Tracking**: `Refs #20785` (ROC Arcade Catalog `#28437`)
- **Primary Sources**:
  - [TinyCircuits — Thumby Color Technical Specifications & Engine Features](https://tinycircuits.com/products/thumby-color)
  - [Raspberry Pi — RP2350 Architecture (Dual Cortex-M33 150 MHz, 520 KB SRAM, TrustZone, SHA-256)](https://www.raspberrypi.com/news/raspberry-pi-pico-2-our-new-5-microcontroller-board-on-sale-now/)
  - [ThumbyDOOM (`austinio7116/ThumbyDOOM`, RP2350 520 KB SRAM + 128×128 SPI LCD native port)](https://github.com/austinio7116/ThumbyDOOM)
  - [Hackaday.io — Homemade Arduboy vs. FX-C (Aug 11, 2026 — 16 MB SPI flash & CartBuilder `BigFX`)](https://hackaday.io/project/206384-homemade-arduboy-vs-fx-c)
  - [Arduboy FX DIY & External Flashcart Architecture Notes (Sep 28, 2025)](https://massa4649.com/arduboy-fx_1/)
  - [ATmega32u4 Arduboy Hardware Memory Budget (`32 KB` Flash / `2.5 KB` SRAM / `1 KB` EEPROM)](https://wenku.csdn.net/column/p5xb6dqg7sx)

## Executive Summary

While fantasy consoles like [WASM-4 & Firefly Zero](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md), [Playdate](./playdate-sdk-30-to-312-season-three-and-1bit-crank-contract-refresh-2026.md), and [TIC-80](./tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026.md) define virtualized or mid-tier handheld budgets, **Arduboy FX / FX-C** (`ATmega32u4` + 16 MB external SPI flash) and **Thumby Color** (`RP2350` + 520 KB SRAM + 16 MB partitioned flash) demonstrate **two opposite physical-hardware solutions to the same multi-game micro-handheld problem**:

1. **Arduboy FX / FX-C (Bootloader-Swapped Flat Flashcart)**: Keeps the runtime brutally minimal (**32 KB MCU Flash**, **2.5 KB SRAM**, **1 KB EEPROM**, **128×64 1-bit OLED**) and bolts on a **16 MB external SPI flash** built offline via browser **CartBuilder** (`BigFX` index lists). A boot menu reflashes the selected game's HEX image into internal MCU flash while games stream large assets/saves from SPI flash on demand.
2. **Thumby Color (Partitioned Filesystem + MicroPython/C++ Engine)**: Moves to a **150 MHz dual-core Arm Cortex-M33 RP2350** (with FPU, **520 KB SRAM** in 10 concurrent banks, **128×128 16-bit color TFT**, rumble motor, 9 buttons, internal RTC) and partitions **16 MB Flash** cleanly into **1 MB firmware**, **2 MB game scratch**, and **13 MB filesystem**, pairing a zero-install USB-C browser editor (`color.thumby.us`) with a built-in MicroPython ECS/physics engine, legacy monochrome Thumby compatibility, and bare-metal C/C++ headroom (capable of running `ThumbyDOOM`).

For **ROC Arcade (`#28437`)**, comparing these two hardware contracts sharpens how we design **strictly partitioned cartridge storage, zero-install browser authoring, deterministic input/haptics descriptors, and backwards-compatibility shims**—without locking ROC Arcade to heavy [Linux handheld CFW stacks](./linux-handheld-cfw-2026-muos-andromeda-knulli-scarab-rocknix-and-portmaster-packaging.md).

## 1. Hardware & Storage-Contract Comparison

| Dimension                    | Arduboy FX / FX-C                                                                               | Thumby Color (TinyCircuits)                                                                                 | ROC Arcade Contract Takeaway                                                                                                                                     |
| ---------------------------- | ----------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **CPU / MCU**                | 8-bit `ATmega32u4`                                                                              | Dual-core 150 MHz Arm Cortex-M33 **RP2350** (FPU + DSP)                                                     | Define a tiered capability profile (strict 2D integer/fixed-point baseline + optional FPU/shader tier).                                                          |
| **Runtime RAM**              | **2.5 KB SRAM** (+ 1 KB EEPROM)                                                                 | **520 KB SRAM** (10 concurrent banks)                                                                       | Explicit hard RAM ceilings (matching [WASM-4's memory-mapped ABI](./roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md)) prevent allocator creep.          |
| **Flash / Cartridge Layout** | 32 KB internal MCU Flash + **16 MB external SPI flashcart** (flat index built by `CartBuilder`) | **16 MB Flash** partitioned into **1 MB firmware / 2 MB game scratch / 13 MB filesystem**                   | Separate **immutable firmware/runtime**, **bounded per-game scratch/save quota**, and **cartridge library storage** so one buggy game cannot brick the launcher. |
| **Display**                  | 128×64 1-bit monochrome OLED                                                                    | 0.85" **128×128 16-bit color TFT LCD**                                                                      | Fixed-aspect low-res logical framebuffers scale cleanly from micro-handhelds to desktop/web canvases.                                                            |
| **Inputs & Haptics**         | D-pad + A/B                                                                                     | 9 buttons (D-pad, A/B, Menu, 2 shoulder buttons) + **DC rumble motor** + internal RTC                       | Include optional **haptic pulse** and **dedicated Menu/Home interrupt** + **RTC** in the host ABI contract.                                                      |
| **Authoring & Distribution** | C/C++ (Arduino) → `.hex` + browser `CartBuilder` multi-cart bundler                             | **MicroPython** (built-in ECS, 2D sprites/physics, `.wav`/`.bmp`) via browser USB-C editor _or_ Arduino/C++ | Support both a low-boilerplate high-level authoring loop (Roc) and zero-install browser deployment/testing.                                                      |
| **Backwards Compatibility**  | Runs classic Arduboy games alongside FX streaming titles                                        | Built-in **legacy monochrome Thumby compatibility layer** (100+ original titles)                            | Version the cartridge header so future ROC Arcade hosts preserve v1 cartridges via thin compatibility adapters.                                                  |

## 2. Design Trade-Offs & Failure Modes

1. **Flat Flashcart Index vs. Live Filesystem**: Arduboy FX's flat SPI flashcart (`CartBuilder`) has near-zero runtime RAM overhead and boots instantly, but adding or updating a single game typically requires rebuilding/flashing a cart image and wears internal MCU flash on every game switch. Thumby Color's `1 MB / 2 MB / 13 MB` partitioned filesystem enables drag-and-drop multi-game management and isolated scratch storage, at the cost of filesystem/MicroPython runtime overhead.
2. **MicroPython Convenience vs. Bare-Metal Determinism**: Thumby Color's MicroPython engine makes 128×128 ECS/physics games approachable in a browser tab, but GC pauses and interpreter overhead push demanding 3D/action ports (like `ThumbyDOOM`) down to native C/C++. Roc's AOT-compiled, reference-counted/arena-friendly execution model sits in the sweet spot: high-level ergonomics without stop-the-world GC spikes.
3. **Physical Ergonomics & Battery Ceiling**: At `51.6 × 30.0 × 11.6 mm` with a `110 mAh` LiPo (~2 hours runtime), micro-handhelds prove that **instant boot-to-play and sub-minute arcade loops** matter more than deep menus—reinforcing ROC Arcade's instant-resume cartridge UX.

## 3. Actionable Patterns for ROC Arcade (`#28437`)

1. **Three-Zone Storage Contract**: Mirror Thumby Color's `firmware / scratch / library` partitioning in ROC Arcade's host specification—giving every cartridge a fixed, bounded persistent save/scratch slot (preventing runaway storage writes) decoupled from the read-only cartridge bundle and host runtime.
2. **Browser Multi-Cart Bundler (`CartBuilder` Pattern)**: Offer a web-based ROC Arcade packager that composes curated multi-cartridge collections (with manifest index, thumbnails, and metadata) into a single downloadable bundle for offline web, Android, or handheld launchers.
3. **Hardware-Ready Input & Haptics Descriptor**: Keep the mandatory ROC Arcade input surface compact (D-pad + A/B + Menu), while exposing optional L/R shoulder buttons, 1-channel haptic rumble pulse, and wall-clock RTC as capability-queried host extensions.
