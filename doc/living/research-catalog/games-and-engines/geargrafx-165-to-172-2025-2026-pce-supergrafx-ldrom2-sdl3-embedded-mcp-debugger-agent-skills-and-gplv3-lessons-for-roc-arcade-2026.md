# `Geargrafx` `1.6.5`–`1.7.2` (2025–2026): PC Engine / SuperGrafx / CD-ROM² / LaserActive `LD-ROM²` Emulation, SDL3, Embedded `--mcp-stdio` Hardware Debugger & Agent Skills, and GPL-3.0+ Lessons for ROC Arcade (`#28437`)

- **Catalog lane**: Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Status**: Living research note (producer-side static audit; `Refs #20785`, ROC Arcade Catalog `#28437`)
- **Last verified**: 2026-12-30
- **Primary sources**:
  - [GitHub — `drhelius/Geargrafx`](https://github.com/drhelius/geargrafx) (README, SDL3 build, `turbo-tests` hardware accuracy, LaserActive `.mmi` `LD-ROM²`, Agent Skills, GPL-3.0+)
  - [GitHub — `drhelius/Geargrafx/MCP_README.md`](https://github.com/drhelius/Geargrafx/blob/main/MCP_README.md) (`--mcp-stdio` setup, hardware resource URIs, `write_huc6280_register`, `get_huc6280_status`, sprite viewer, symbols, input state)
  - [InsertMoreCoins — Geargrafx 2026 Guide & Changelog (`1.6.10` MCP, CD-ROM² / Super CD-ROM² / Arcade CD-ROM², TurboTap, Libretro)](https://www.insertmorecoins.es/en/geargrafx-pc-engine-turbografx-emulator/) (March 26, 2026)
  - [AEP Emulation Page — `Geargrafx 1.7.2` Release Tracking](https://www.aep-emu.de/flarum/public/d/9-emulator-news?page=4) (April 27, 2026)
  - [Rodrigo Copetti — PC Engine / TurboGrafx-16 Architecture](https://www.copetti.org/writings/consoles/pc-engine/) (HuC6280, HuC6270 VDC, HuC6260 VCE, 5-bit wavetable PSG)

---

## Executive Summary

**`Geargrafx`** (`drhelius/Geargrafx`, `1.6.5` -> `1.6.10` -> `1.7.2+` across late 2025–2026, **GPL-3.0-or-later**) is a cross-platform (macOS, Windows, Linux, BSD, and Libretro) emulator and developer workbench for the full NEC/Hudson Soft **PC Engine / TurboGrafx-16 / SuperGrafx / CD-ROM² / Super CD-ROM² / Arcade CD-ROM² / Pioneer LaserActive `LD-ROM²`** hardware family.

What makes `Geargrafx` uniquely relevant to the **ROC Arcade Catalog (`#28437`)** is not just its `100%` pass rate on `turbo-tests` hardware test ROMs or its SDL3 + programmable CRT shader frontend, but its **first-class embedded Model Context Protocol (MCP) server (`--mcp-stdio`) paired with distributable Agent Skills (`geargrafx-debugging` and `geargrafx-romhacking`)**. Rather than bolting on brittle screenshot scraping, `Geargrafx` exposes structured hardware inspection resources (`geargrafx://hardware/huc6280_cpu`, `huc6270_vdc`, `huc6260_vce`, `huc6202_vpc`), live 64-sprite viewers, symbol-table lookup (`PCEAS`, `wla-dx`, `vasm`), execution control, rewind, memory search, and input-state injection directly to coding agents — establishing a concrete architectural blueprint for an **agent-debuggable ROC Arcade host runtime**.

**License & reuse boundary**: `Geargrafx` is **GPL-3.0-or-later**. ROC Arcade (`developing-today/code`) must treat `Geargrafx` as a **clean-room architectural reference** for MCP tool schemas, deterministic debugger surfaces, and symbol-driven inspection — never linking or vendoring GPL-3.0 code into MIT/Apache-2.0 hosts.

---

## 1. Hardware & Media Architecture Coverage

`Geargrafx` targets the entire NEC/Hudson Soft C62 chipset lineage with high-accuracy timing (including HuC6280 block-transfer accuracy and `turbo-tests` compliance):

| Subsystem / Feature      | Target Hardware / Spec                                                                                                            | `Geargrafx` `1.6.5`–`1.7.2` Implementation                                                                                                                                                       |
| :----------------------- | :-------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **CPU & MMU**            | `HuC6280` (enhanced 65C02 at `1.79` / `7.16 MHz`, 8-bit I/O, timer, MPR bank mapping)                                             | Full instruction & block-transfer accuracy; `get_huc6280_status` / `write_huc6280_register` exposed via debugger & MCP                                                                           |
| **Video Pipeline**       | `HuC6270` VDC (64 sprites, 16/scanline, 64 KB VRAM) + `HuC6260` VCE (9-bit RGB, 512 colors) + `HuC6202` VPC (dual-VDC SuperGrafx) | Adjustable scanlines (`224p`, `240p`, manual), RGB or Composite output with optional LPF, programmable CRT shader chain, live 64-sprite viewer                                                   |
| **Audio**                | `HuC6280` 6-channel 5-bit wavetable/DAC PSG + CD-DA / ADPCM                                                                       | Smoother audio sync & fast-forward pacing; CUE audio tracks in raw BIN, WAV, FLAC (`44.1 kHz` 16-bit stereo), or Ogg Vorbis                                                                      |
| **Media Formats**        | HuCard (`.pce`, `.sgx`), CD-ROM² / Super CD-ROM² / Arcade CD-ROM², Pioneer LaserActive `LD-ROM²`                                  | `.pce`, `.sgx`, `.cue`/`.bin`/`.img`/`.iso`, `.zip`, `.chd`, physical CD-ROM discs, and LaserActive `.mmi` (requiring PAC-N1/PCE-LP1 or PAC-N10 BIOS; rewind/run-ahead disabled for LaserActive) |
| **Input & Peripherals**  | 2-button Pad, Avenue Pad 3 (auto-configured), Avenue Pad 6, Mouse, 5-player TurboTap                                              | SDL3 controller hotplugging, shared gamepads across ports, Libretro Quick Menu overrides & RetroAchievements                                                                                     |
| **Frontend & Packaging** | Desktop + Libretro core                                                                                                           | SDL3 frontend, docking multi-viewport debugger UI, `--portable` (`portable.ini`), Single Instance mode, CLI ROM & symbol loading                                                                 |

---

## 2. The Embedded `--mcp-stdio` Hardware Debugger & Agent Skills

Introduced in **`1.6.10`** and expanded across **`1.7.x`**, `Geargrafx`'s MCP integration turns a cycle-accurate retro emulator into an **AI-native hardware verification and homebrew development harness**:

1. **Zero-Friction Local & Remote Transport**:
   - Launches directly over stdio (`geargrafx --mcp-stdio`) or remote transport, integrating with Codex CLI, Claude Code, and GitHub Copilot CLI via standard MCP config.
2. **Structured Hardware & State Resources** (per [`MCP_README.md`](https://github.com/drhelius/Geargrafx/blob/main/MCP_README.md)):
   - **Resource URIs**: `geargrafx://hardware/huc6280_cpu`, `huc6280_instructions`, `huc6280_psg`, `huc6270_vdc`, `huc6260_vce`, `huc6202_vpc`, and `geargrafx://hardware/memory_map`.
   - **Live Execution & Memory Control**: Step/pause/resume, run-to-address, breakpoints, rewind, memory dumps across all memory areas (RAM, VRAM, ROM, CD-ROM RAM, Arcade Card RAM), disassembly around PC or arbitrary address, and live register writes (`write_huc6280_register`).
   - **Visual & Symbol Introspection**: Live 64-sprite viewer returning sprite metadata/images, input-state inspection (effective pressed buttons & pending tap releases), and automatic symbol-file loading (`.sym`, `.lbl`, `.noi` for `PCEAS` old/new, `wla-dx`, and `vasm`).
3. **Bundled Agent Skills (`npx skills add drhelius/geargrafx`)**:
   - **`geargrafx-debugging`**: Guides agents through tracing, breakpoint workflows, hardware inspection, and reverse engineering.
   - **`geargrafx-romhacking`**: Guides cheat creation (`AAAAAA:VV` physical-address RetroArch `.cht` format), memory search, ROM patching, and text translation.

---

## 3. Failure Modes, Caveats & Trade-Offs

1. **Save-File Format Breaks Across Minor Releases**: Changelogs explicitly warn that save file formats changed without backward compatibility during the `1.6.x` evolution — a cautionary reminder that deterministic arcade hosts should version and migrate save-state/checkpoint schemas (e.g., BESS-style tagged chunks).
2. **LaserActive `.mmi` Rewind & Run-Ahead Disabled**: Because LaserActive `LD-ROM²` streams multi-gigabyte optical/video tracks, desktop rewind and run-ahead are disabled when running `.mmi` media.
3. **External BIOS Requirement for Optical Media**: CD-ROM² requires a user-supplied System Card BIOS (System Card 3.0 recommended) and LaserActive requires a PAC-N1/PCE-LP1 or PAC-N10 BIOS.
4. **GPL-3.0+ Copyleft Boundary**: `Geargrafx` is licensed under GPL-3.0-or-later, preventing direct code reuse inside permissive (MIT/Apache-2.0) ROC Arcade host crates; only clean-room protocol/UX patterns may be adopted.

---

## 4. Concrete Lessons for ROC Arcade (`#28437`) & `developing-today/code`

1. **Ship a Built-In `--mcp-stdio` Debug Mode in the ROC Arcade Host Runtime**:
   - Mirror `Geargrafx`'s clean separation between the normal player loop and an opt-in `--mcp-stdio` headless/windowed debug mode exposing:
     - **Structured State URIs** (`rocarcade://runtime/state`, `rocarcade://runtime/sprites`, `rocarcade://runtime/audio`, `rocarcade://runtime/inputs`),
     - **Deterministic Frame Stepping & Rewind** (`step_frames(n)`, `get_frame_hash()`, `inject_input(frame, mask)`), and
     - **Symbol / Entity Inspection** tied directly to Roc model snapshots rather than relying on fragile OCR/pixel-diffing alone.
2. **Pair the Host MCP Server with a Repo-Bundled Agent Skill**:
   - Just as `drhelius/geargrafx` pairs its MCP server with `geargrafx-debugging`, bundle a small `roc-arcade-debugging` skill in `developing-today/code` so agents can deterministically reproduce physics bugs, verify 60 Hz frame pacing, and assert score/collision invariants across all `#28437` arcade titles.
3. **Versioned Portable Save/Replay Envelopes**:
   - Avoid `Geargrafx`'s breaking save-format churn by adopting explicit schema version headers on all ROC Arcade replay logs and save states from day one.

---

## Related Research Catalog Entries

- [PC Engine / TurboGrafx-16 (`HuC6280` MMU, VDC, Wavetable PSG) & `HuC`/`PCEAS` Homebrew Architecture Lessons](./pc-engine-turbografx16-huc6280-mmu-vdc-wavetable-psg-and-huc-pceas-homebrew-architecture-lessons-for-roc-arcade-2026.md)
- [Headless CLI & MCP Agent Game Authoring for ROC Arcade (Starter)](./headless-cli-and-mcp-agent-game-authoring-for-roc-arcade-starter.md)
- [`egui` `0.35`–`0.38.1`: AccessKit, `egui-mcp`, Skrifa, and Embedded View for Launchers](./egui-035-to-0381-accesskit-egui-mcp-skrifa-and-embedded-view-for-launchers-2026.md)
- [Cocos 4 MIT Open Source, Headless CLI, MCP, and `pink`](./cocos-4-mit-open-source-headless-cli-mcp-and-pink-2026.md)
- [`mGBA` `0.10.5`–`0.11`: GBA/GB Accuracy, Savestate-in-PNG, Lua Scripting, and GDB Stub](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)
- [`SameBoy` `1.0`–`1.0.5`: BESS Portable Savestates, C ABI, Band-Limited Audio, and Expat License Boundary](./sameboy-10-to-105-2025-2026-bess-portable-savestates-lib-c-abi-band-limited-audio-and-expat-license-boundary-vs-mgba-and-mesence-for-roc-arcade-2026.md)
- [`BizHawk` `2.10`–`2.11.1`: Waterbox Determinism, `.bk2`, TAStudio Greenzone, and Lua Automation](./bizhawk-210-to-2111-and-dec-2026-dreamcast-waterbox-determinism-bk2-tastudio-greenzone-and-lua-automation-for-roc-arcade-2026.md)
- [Zero Internal Lag Input Pipeline & Preemptive Frames for ROC Arcade](./zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade.md)
