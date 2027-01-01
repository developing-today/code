# Project OutFox (`0.5.0` Final Alpha, 2025–2026) & Etterna (`0.74.3`–`0.74.4`): StepMania 5 Rhythm Arcade Forks, Closed-Source vs. MIT/GPLv3 License Boundaries, Multi-Mode Chart Ingestion, MinaCalc/Wife3 Scoring & Roc Arcade Design Lessons

- **Catalog lane**: Games & Engines (Lane 1)
- **Batch**: `research-library-lane1-b201-v1`
- **Status**: `r2` deep-dive reference (verified against 2025–2026 primary release notes, wikis, and engine chronicles as of December 2026)
- **Scope**: Comparative architecture of **Project OutFox** (`OF5.0.0-043` Final Alpha + 2026 Engine Chronicles #24–#28) and **Etterna** (`v0.74.3`–`v0.74.4`), contrasting both against sibling fork [ITGmania](./itgmania-10-to-13-2025-2026-gplv3-stepmania-rhythm-arcade-engine-pack-ini-syncbias-wasapi-hidapi-lights-and-stepparity-for-roc-arcade-2026.md) across licensing (`MIT` vs. `GPLv3` vs. closed-source), multi-mode simfile parsing, millisecond-precision scoring/difficulty evaluation (`Wife3` / `MinaCalc`), audio/input latency pipelines, and concrete design lessons for the **ROC Arcade Catalog (`#28437`)**.

---

## 1. Executive Summary & Architectural Verdict

The original **StepMania 5** (`5.0.12` / `5.1-beta2`, MIT-licensed) codebase fractured into three active, philosophically distinct rhythm arcade engines by 2025–2026:

1. **ITGmania (`1.0`–`1.3`, GPLv3)** — Narrowly optimized for 4-panel dance-pad arcade cabinets, GrooveStats, WASAPI/HIDAPI lights, and Simply Love parity (covered in [our sibling ITGmania deep dive](./itgmania-10-to-13-2025-2026-gplv3-stepmania-rhythm-arcade-engine-pack-ini-syncbias-wasapi-hidapi-lights-and-stepparity-for-roc-arcade-2026.md)).
2. **Project OutFox (`0.5.0` Final Alpha / `OF5.0.0-043`, closed-source fork of MIT StepMania 5)** — Positioned as a multi-mode "museum and sandbox" supporting **18–21 rhythm game modes** and **15+ simfile formats**, modernizing StepMania's loader (`CacheOnly` boot for 30,000+ songs), FFmpeg hardware video decoding, Wayland/Steam Deck/Raspberry Pi ARM64 support, and modular Lua theming.
3. **Etterna (`0.74.3`–`0.74.4`, MIT-licensed fork of StepMania 5.0.12)** — Laser-focused on high-speed keyboard Vertical Scrolling Rhythm Games (VSRG), introducing continuous millisecond-offset scoring (**Wife3**), automated algorithmic difficulty rating (**MinaCalc**), threaded networking/RPC, 128-channel audio polyphony, and high-noterow marathon fixes (`>50,000` noterows).

For **ROC Arcade (`#28437`)**:

- **Adopt Etterna's MIT-licensed scoring & telemetry patterns** (continuous millisecond-offset curves, interactive evaluation offset plots, algorithmic pattern-density tagging, and non-blocking threaded network/RPC workers) as reference architecture for any Roc Arcade rhythm title.
- **Study OutFox's "Every Mode Has Its Own Contract" & `CacheOnly` catalog architecture**—separating chart ingestion parsers from per-mode timing/judgement rules and decoupling song-pack indexing from cold boot—while **strictly respecting OutFox's closed-source boundary** (never copying decompiled logic or assuming upstream open-source availability).

---

## 2. Project OutFox (`0.5.0` Final Alpha & 2026 Engine Chronicles)

### 2.1 Origins, Licensing & Governance Boundary

Project OutFox (formerly StepMania 5.3 / FoxMania) forked the MIT-licensed StepMania 5.0.12 / 5.1-beta codebase to modernize rendering, audio, and online profiles ([ITG Wiki — StepMania Forks](https://itgwiki.dominick.cc/en/software/stepmania-forks); [StepMania — Wikipedia](https://en.wikipedia.org/wiki/StepMania)). Because StepMania 5 is MIT-licensed, Team Rizu operates OutFox as a **currently closed-source** fork (the [OutFox FAQ](https://outfox.wiki/user-guide/meta/faq) states an intention to open-source in the future, though no source release date or final license has shipped as of late 2026). Community content packs such as **OutFox Serenity** are distributed separately on a non-commercial/hobbyist basis, and the website documentation is CC-BY-SA 4.0 ([Project OutFox Announcements](https://projectoutfox.com/news/category/announcements)).

### 2.2 Multi-Mode Engine & Simfile Ingestion (`OF5.0.0-043`, Sep 2025 – Late 2026)

Unlike ITGmania (4-panel pad) or Etterna (keyboard VSRG), OutFox targets **18–21 rhythm game modes** covering dance (`Dance`, `Pump`), key/turntable (`Be-mu`, `Po-mu`), percussion (`Taiko`, `Bongo`, `Gddm`), and guitar/band (`Rb`, `Gh`) ([Project OutFox Home](https://projectoutfox.com/); [SteamDB App 1751820](https://steamdb.info/app/1751820/)).

- **Simfile Format Compatibility**: Parses `.bms`, `.bml`, `.bme`, `.chart`, `.dwi`, `.dtx`, `.gda`, `.ksf`, `.mc`, `.mid`, `.osu`/`.osz`, `.pms`, `.qua`/`.qp`, `.sma`, `.sm`, `.ssc`, and `.tja` ([Project OutFox Home](https://projectoutfox.com/)).
- **2025–2026 Engine Architecture (`OF5.0.0-043`, Sep 7, 2025 & Aug 2026 Engine Chronicles #24–#28)**:
  - **`CacheOnly` Boot Mode & Threaded NVMe Loader**: Loads **30,000+ songs in seconds** by trusting a prebuilt cache index and parallelizing NVMe/SSD scans ([GitHub Releases — `TeamRizu/OutFox`](https://github.com/TeamRizu/OutFox/releases)).
  - **Hardware-Accelerated FFmpeg & Audio Stack**: Replaced legacy software decoding with hardware-accelerated FFmpeg video/audio drivers to lower CPU load on SBCs and handhelds, alongside `rtAudio` latency fixes for Linux/macOS.
  - **Modular Lua Theming & Advanced Timing Windows**: Introduced on-demand Lua **Modules** (avoiding loading every global script on every screen), user-selectable timing-window presets with up to **10 distinct judgments** (beyond classic 5-tier StepMania windows), global cross-mode noteskins, and external `Appearance/` folders for judgment fonts and avatars ([OutFox 5.3 Alpha 4.0 Architecture Notes](https://projectoutfox.com/news/stepmania-53-alpha-40-released)).
  - **Platform Expansion**: Native builds for Windows x64, macOS, Linux (with major Wayland fixes), **Steam Deck** (fixing dock/undock controller remapping and L-Tek pad missing-up-button bugs), and **Raspberry Pi Debian 12 ARM64 (`aarch64`)** ([`TeamRizu/OutFox` Releases](https://github.com/TeamRizu/OutFox/releases)).
  - **2026 Contract Refactoring**: Engine Chronicles #26–#28 (Aug 2026) document formalizing per-mode contracts (_"Every Mode Has Its Own Contract"_), deterministic gameplay judgment tracing (_"Tracing Gameplay Judgements"_), and expanded telemetry (_"Measuring More Than Gameplay"_) ([Project OutFox Home](https://projectoutfox.com/)).

---

## 3. Etterna (`0.74.3`–`0.74.4`, 2025–2026): Keyboard VSRG & Algorithmic Scoring

### 3.1 Architecture & MIT Open-Source Posture

**Etterna** (`github.com/etternagame/etterna`) is an **MIT-licensed** C++ fork of StepMania 5.0.12 purpose-built for high-density keyboard VSRG play, backed by `EtternaOnline` leaderboards and an MIT-licensed Node.js/TypeScript multiplayer server (`NodeMultiEtt`) ([`etternagame/etterna` README](https://github.com/etternagame/etterna); [Etterna Project Org](https://github.com/etternagame)).

### 3.2 Key Technical Innovations & `0.74.x` (2025–2026) Releases

- **Wife3 Millisecond Scoring**: Instead of coarse discrete bucket weights (Marvelous/Perfect/Great), Etterna evaluates every tap's exact millisecond offset against a continuous normal-distribution/sigmoid curve (**Wife3**), rewarding tight accuracy across the entire chart and supporting Judge 4–9 scaling without invalidating raw replay offset data.
- **MinaCalc Difficulty Calculator**: Computes per-skillset difficulty ratings (stream, jumpstream, handstream, stamina, jackspeed, chordjack, technical) directly from chart note-density timelines; `0.74.x` tuned 5k calculations and nerfed abusable anchor patterns ([`etternagame/etterna` Releases](https://github.com/etternagame/etterna/releases)).
- **Runtime & Latency Engineering (`0.74.0`–`0.74.4`, Jan–Apr 2025 through 2026)**:
  - **Off-Main-Thread Networking**: Moved `NetworkSyncManager` and Discord RPC off the main render/input loop to eliminate frame hitches during gameplay.
  - **Audio Polyphony & Unpitched Rates**: Expanded max simultaneous playing sounds from **32 → 128** and fixed assert crashes in default unpitched rate playback (`0.74.3`, Jan 11, 2025) ([StepMania Build Archive — `0.74.3`](https://josevarela.net/SMArchive/Builds/BuildChangeLogs.php?Version=ETT0.74.3)).
  - **Marathon Chart Scale**: Fixed a bug where the final notes and holds in marathon charts exceeding **50,000 noterows** became invisible and unhittable (`0.74.3`).
  - **Multi-Key & Gameplay Extensions**: Added optional **"Hold Releases"** judging (requiring holds to be held cleanly to the tail), Pop'n 5k/9k noteskin loading via `.pms`/`.bms`, and interactive click-and-drag region selection on evaluation **Offset Plots** in the `Til' Death` theme ([`etternagame/etterna` Releases](https://github.com/etternagame/etterna/releases)).

---

## 4. Three-Way Comparison: Project OutFox vs. Etterna vs. ITGmania

| Dimension                 | Project OutFox (`OF5.0.0-043`)                                          | Etterna (`0.74.3`–`0.74.4`)                                      | ITGmania (`1.0`–`1.3`)                                |
| :------------------------ | :---------------------------------------------------------------------- | :--------------------------------------------------------------- | :---------------------------------------------------- |
| **License**               | **Closed-source** (forked from MIT SM5; future OSS promised, unshipped) | **MIT** (fully open C++ client + MIT TS server)                  | **GPLv3** (copyleft)                                  |
| **Primary Target**        | Multi-mode rhythm museum (**18–21 modes**, 15+ formats)                 | High-FPS keyboard VSRG (4k–9k)                                   | 4-panel dance pad / ITG arcade cabinets               |
| **Scoring & Difficulty**  | Modular presets (up to 10 judgments, ECFA/ITG/SM)                       | **Wife3** continuous ms curve + **MinaCalc** skillset ratings    | ITG/FA+ pad scoring + GrooveStats / Stamina RPG       |
| **Library Scale & Boot**  | **`CacheOnly` boot** (30,000+ songs in seconds), threaded NVMe loader   | Fast song search, marathon `>50k` noterow fix                    | `Pack.ini` metadata & tournament sync                 |
| **Hardware & Platforms**  | Win64, macOS, Linux (Wayland), Steam Deck, **RPi ARM64**; Steam Q4 2026 | Win64 (`winget`), macOS (unsigned DMG + Homebrew OpenSSL), Linux | Win/macOS/Linux + WASAPI/HIDAPI arcade cabinet lights |
| **Wasm / Android Status** | Desktop + ARM64 Linux SBCs (no browser Wasm target)                     | Desktop only (C++/FFmpeg/OpenSSL; no Wasm/Android)               | Desktop/arcade cabinets only                          |

---

## 5. Concrete Design Lessons for ROC Arcade (`#28437`)

1. **Separate Pure Chart/Judgement Logic from Host I/O (Roc Strength)**:
   - OutFox's 2026 _"Every Mode Has Its Own Contract"_ refactor and Etterna's pure millisecond offset replay model map cleanly onto a **Roc pure-functional game core**: feed `(audio_sample_time_us, input_event_timestamp_us, chart_notes)` into a deterministic Roc state machine that emits continuous offset telemetry (Wife3-style curve + discrete arcade grade buckets) without touching OS threads or audio drivers.
2. **Sample-Accurate Audio Clocking Over Wall-Clock Timers**:
   - All three StepMania forks fight audio-driver drift (`rtAudio`, WASAPI, PulseAudio). For ROC Arcade rhythm titles, drive note scroll and hit-window evaluation strictly from the **audio hardware sample clock** (see sibling audio host references: [Kira](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md), [Firewheel](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md), [FunDSP](./fundsp-020-to-0230-2025-2026-pure-rust-composable-audio-dsp-simd-net-sequencer-nostd-wasm-and-vs-firewheel-kira-furnace-for-roc-arcade-2026.md), and [SDL3 Mixer 3](./sdl3-34-mixer-3-image-34-and-raylib-62-ros-audit-late-2026-refresh.md)) rather than frame `dt`.
3. **Never Block the Input/Render Thread**:
   - Etterna's move of `NetworkSyncManager` and Discord RPC onto background threads and OutFox's `CacheOnly` catalog boot are mandatory hygiene rules for arcade cabinets and Web/Android targets—any leaderboard upload, shader compile, or song-pack scan on the main thread ruins rhythm timing.
4. **License & Distribution Hygiene**:
   - If ROC Arcade ever ingests community `.sm`/`.ssc` or `.osu` charts, write a clean-room MIT/Apache-2.0 parser in Roc/Rust (referencing only Etterna's MIT codebase or public format specs—never copying GPLv3 ITGmania code or reverse-engineering closed-source OutFox binaries).
5. **Cross-Platform / Wasm / Android Implications**:
   - None of OutFox, Etterna, or ITGmania target WebAssembly or Android because of legacy C++/OpenGL/FFmpeg/OpenSSL coupling. A Roc + Rust/Wasm/SDL3 host can deliver **sub-frame rhythm play in browsers and Android** (pairing hardware-clocked WebAudio/Oboe with [low-latency input/frame-pacing patterns](./retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026.md)).

---

## 6. Sources & References

1. [Project OutFox Official Site & 2026 Engine Chronicles (#24–#28)](https://projectoutfox.com/) — Verified 18-mode catalog, 15+ simfile format list, and August 2026 Engine Chronicles.
2. [GitHub Releases — `TeamRizu/OutFox` (`OF5.0.0-043` Final Alpha, Sep 2025)](https://github.com/TeamRizu/OutFox/releases) — Verified `CacheOnly` 30,000+ song boot, threaded NVMe loader, FFmpeg hardware acceleration, Steam Deck/L-Tek fixes, Wayland, and Raspberry Pi ARM64 builds.
3. [Project OutFox Wiki — FAQ](https://outfox.wiki/user-guide/meta/faq) — Verified closed-source status, StepMania 5.0.12/5.1 backwards compatibility, and XInput/controller mapping details.
4. [ITG Wiki — StepMania Forks](https://itgwiki.dominick.cc/en/software/stepmania-forks) — Verified governance and licensing comparison across StepMania 5 (MIT), ITGmania, and Project OutFox.
5. [SteamDB — Project OutFox (App 1751820)](https://steamdb.info/app/1751820/) — Verified 21-mode Steam listing and Q4 2026 release-window metadata.
6. [GitHub — `etternagame/etterna` & Releases (`v0.74.x`)](https://github.com/etternagame/etterna/releases) — Verified MIT license, MinaCalc 5k updates, Hold Releases, off-main-thread `NetworkSyncManager`/Discord RPC, 128-sound polyphony, and interactive Offset Plot.
7. [StepMania Build Archive — Etterna `0.74.3` Changelog (Jan 11, 2025)](https://josevarela.net/SMArchive/Builds/BuildChangeLogs.php?Version=ETT0.74.3) — Verified 50,000+ noterow marathon visibility fix, Pop'n `.pms`/`.bms` support, and unpitched-rate crash fix.
8. [Winstall / Winget — Etterna `0.74.4` Package Metadata](https://winstall.app/apps/EtternaProject.EtternaGame) — Verified `0.74.4` release and MIT license metadata.

### Related Sibling Catalog References

- [ITGmania `1.0`–`1.3` (2025–2026): GPLv3 StepMania Rhythm Arcade Engine, `Pack.ini`, SyncBias, WASAPI/HIDAPI Lights & StepParity](./itgmania-10-to-13-2025-2026-gplv3-stepmania-rhythm-arcade-engine-pack-ini-syncbias-wasapi-hidapi-lights-and-stepparity-for-roc-arcade-2026.md)
- [Kira (Rust): Expressive Game Audio Clocks, Tweens, Mixer & Wasm Limits](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
- [Firewheel `0.15` & Bevy Seedling (2025–2026): Realtime-Safe Rust Audio Graph & Sample-Accurate Scheduling](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md)
- [FunDSP `0.20`–`0.23.0` (2025–2026): Pure-Rust Composable Audio DSP, SIMD & `Net`/`Sequencer`](./fundsp-020-to-0230-2025-2026-pure-rust-composable-audio-dsp-simd-net-sequencer-nostd-wasm-and-vs-firewheel-kira-furnace-for-roc-arcade-2026.md)
- [RetroArch & Libretro Run-Ahead, Preemptive Frames & Frame-Delay Latency Architecture](./retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026.md)
- [MAME `0.285`–`0.289` & FBNeo/Fightcade (2026): C++20, Lua Plugins, CHD Preservation & GGPO Arcade Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
