# Picotron Beta (v0.3.0d2) — Lexaloffle's 16-Bit Fantasy Workstation, PFX6416 Synth & POD Cartridges

- **Slug**: `picotron-beta-fantasy-workstation-pfx6416`
- **Category**: `software-tools`
- **Lane**: `lane-1 (games-and-engines)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [POD & `.p64`/`.p64.png` Cartridge Format Spec](../protocols-standards/pod-picotron-object-data-cartridge-spec.md)
  - [MML & WebAudio Chiptune Synthesis](./mml-webaudio-chiptune.md)
  - [Deterministic Replay Overlays](../topics-concepts/deterministic-replay-overlays.md)
  - [id-run-v1 Protocol](../protocols-standards/id-run-v1.md)
  - [ROC Arcade Catalog (`doc/roc-arcade-program/STATUS.md`)](../../../roc-arcade-program/STATUS.md)

## 1. Executive Summary & Evolution (2024–2026)

**Picotron** (`lexaloffle.com/picotron.php`, proprietary, \$19.99) is Joseph White's (_zep_) follow-up to the 8-bit fantasy console PICO-8, explicitly positioned as a **16-bit-inspired Fantasy Workstation** rather than a single-cartridge console. Announced as "Machine 3" in June 2021, Picotron launched in Alpha on Pi Day (March 14, 2024), added **Splore** BBS browsing in v0.2.2 (January 2026), and reached **Beta v0.3.0** on March 14, 2026 (current release `v0.3.0d2`, late 2026).

Unlike PICO-8's rigid 128x128 fixed-tool sandbox, Picotron runs a self-hosted virtual desktop OS where every bundled editor (code, sprites, tile maps, SFX, tracker, file browser, terminal) is itself a userland Lua 5.4 program that users can inspect, modify, and reload live.

## 2. Virtual Hardware Architecture & Specifications

| Subsystem             | Verified Specification (`v0.3.0d2`)                                                                                             | Engineering Significance                                                                                                                                                              |
| :-------------------- | :------------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Display**           | **480x270** (16:9), plus **240x135** and **160x90**; 32 default / **64 definable colors**                                       | Exact integer scaling into 1920x1080 (4x) and 3840x2160 (8x); supports 8x8 fill patterns, palette swapping/blending, stencil bits, and `tline3d` perspective-correct texture mapping. |
| **CPU & Processes**   | Modified **Lua 5.4 VM per process**, **8 MIPS** total budget across processes, **16 MB RAM**                                    | Fixed instruction-rate throttling yields consistent frame pacing from high-end desktops down to low-power netbooks and HTML5 exports.                                                 |
| **Audio (`PFX6416`)** | **64-node, 16-channel** real-time synthesizer + 8-channel tracker                                                               | Nodes generate wavetables or apply FM/Ring modulation, delay, HP/LP resonant filters, and waveshaping; full custom-instrument songs fit in **5–20 KB**.                               |
| **Storage & Carts**   | Virtual filesystem + **POD (Picotron Object Data)**; `.p64` (git-friendly text, RAM-limited) or `.p64.png` (**max 256 KB** ROM) | Cartridges are folders-as-bundles containing code, assets, and custom tools; `store()` serializes Lua tables directly as POD.                                                         |
| **Host Platforms**    | 64-bit Windows, macOS, Linux, Raspberry Pi (64-bit), standalone binary & HTML5 Web export                                       | **64-bit only as of 2026** due to heavy reliance on 64-bit IEEE-754 floating-point values.                                                                                            |

## 3. Design Trade-offs & Failure Modes

- **No Native PICO-8 Backward Compatibility**: Although Picotron shares a PICO-8-like API surface, it deliberately does **not** run PICO-8 cartridges natively because PICO-8 uses 16.16 fixed-point numbers while Picotron relies on 64-bit Lua 5.4 floats (`double`). Porting PICO-8 games requires auditing wrap-around arithmetic and fixed-point precision assumptions.
- **Proprietary Runtime Lock-In**: Picotron's VM and exporters are closed-source proprietary software; long-term preservation or embedding inside an open-source arcade platform (`id` / ROC Arcade) cannot legally re-host the runtime binary without licensing, though its **design grammar** (8 MIPS deterministic budget, 480x270 integer-scaled 16:9 canvas, POD table serialization, 5–20 KB synth patches) is a goldmine of architectural patterns.
- **Floating-Point Determinism Risk**: Moving from PICO-8's 16.16 fixed-point to 64-bit host floats simplifies 3D (`tline3d`) and workstation tooling, but introduces subtle cross-platform divergence risks for strict frame-by-frame lockstep replay if transcendentals (`sin`/`cos`) differ across host libm implementations.

## 4. Cross-Platform, Wasm & Android Implications

- **Web / HTML5 Export**: Picotron v0.2+ includes an HTML5 exporter (`Picotron Playground` / standalone web bundles) and Splore BBS cart browsing, allowing instant browser play without native installation.
- **32-Bit & Mobile Constraints**: Because Picotron requires 64-bit floats natively, legacy 32-bit ARM retro handhelds cannot run it efficiently; modern 64-bit Android devices can run exported HTML5 builds in mobile browsers.

## 5. Relevance to `developing-today/code` (ROC Arcade `#28437`, `id`, `Launchpad`)

- **480x270 Integer-Scaled 16:9 Target**: Adopting `480x270` (or `240x135`) as a standard virtual resolution tier in `doc/roc-arcade-program/` guarantees crisp integer scaling on 1080p (4x), 1440p (5.33x/letterboxed 5x), and 4K (8x) displays while keeping pixel-art budgets approachable.
- **Tiny Procedural Audio Budgets**: `PFX6416`'s 5–20 KB song footprint reinforces our `id-audio-mml` / WebAudio procedural synthesis strategy over shipping multi-megabyte MP3/OGG loops in browser arcade bundles.
- **Self-Contained Cartridge + POD Pattern**: Storing a game's code, palette, level tables, and replay metadata as a single git-friendly text bundle (`.p64`) plus a compact shareable binary/PNG capsule (<=256 KB) is an ideal inspiration for ROC Arcade cartridge packaging and `id-run-v1` replay sharing.

## 6. Primary Citations & Links

- [Lexaloffle Official Picotron Page (`v0.3.0d2` Specs & Features)](https://www.lexaloffle.com/picotron.php)
- [Picotron Architecture & Release History (Wikipedia, updated 2026)](https://en.wikipedia.org/wiki/Picotron)
