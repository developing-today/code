# Shmupmame 6.0 (Dec 2026): MAME 0.290-Branch Low-Latency Run-Ahead Drivers, Seibu SPI `YMF271`, Per-Game Hz Autofire & Godot 4.9-dev1 Milestone

**Last verified:** 2027-01-01
**Lane:** Research Library Lane 1 — Games & Engines (`research-library-lane1-b236-v1`)
**Repository base:** `a21e5b4bc1dfc072da1016875efd660f34d070f7`
**Scope:** Strictly additive entry filling a zero-coverage gap on **`Shmupmame 6.0` (December 2026)** — an arcade shmup-focused fork of MAME syncing current `0.290`-branch timing and accuracy fixes alongside driver-level run-ahead latency reduction and cabinet-grade autofire controls — plus a brief milestone marker for **`Godot 4.9-dev1` (Dec 23, 2026)**.

## Why This Additive Entry Exists

Existing Lane 1 catalog entries cover [MAME 0.285–0.289 & FBNeo](mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md), [HBMAME 0.289.8 native macOS Metal](hbmame-0289-8-native-macos-metal-retroarch-metal-3d-cores-and-n2-bevy-editor-014-alpha-dec-2026.md), [CAVE CV1000](cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md), [Toaplan v2 / Raizing 8ing GP9001](toaplan-v2-and-raizing-8ing-gp9001-arcade-hardware-architecture-68000-dual-vdp-v25-hd647180-ymz280b-594hz-mister-fpga-k3-and-roc-arcade-lessons-2026.md), and [RetroArch/libretro run-ahead](retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026.md), but **Shmupmame** had zero coverage anywhere in `doc/living/research-catalog/games-and-engines/`.

## Shmupmame 6.0 (December 2026)

Source: [Shmupmame WIP Changelog](https://shmupmame.wordpress.com/changelog/) (v6.0, December 2026).

### Upstream Sync & Driver Fixes (Current MAME `0.290` Branch)

- **CAVE CV1000 (`cv1k`):** Pulls timing updates from the current December 2026 MAME `0.290` branch (note: official MAME Release Dates wiki marks `0.290` as in-cycle as of Dec 22, 2026 per [MAME Release Dates](https://pleasuredome.miraheze.org/wiki/MAME_Release_Dates)).
- **Konami GX:** Emulates the `ESC` chip for _Sexy Parodius_, _Salamander 2_, and _Gokujou Parodius_.
- **Seibu SPI (_Raiden Fighters_, _Raiden Fighters 2_, _Raiden Fighters Jet_, _Viper Phase 1_):** Integrates a new `YMF271` sound core plus _Raiden Fighters Jet_ speedup fixes.
- **NMK16 & Jaleco Mega System 32 (`MS32`):** Fixes background bank and sound CPU clock for _Thunder Dragon 2_ / _Macross II_, scroll and background bank for _Mustang_, and `MS32` sprite priority (_P-47 Aces_, _Gratia_, _Game Paradise_).
- **Additional driver updates:** _Xexex_ stage 4 boss colors, Irem/NEC CPU fixes (_Lethal Thunder_), SH-2 CPU fixes, and Sega ST-V video fixes.

### Low-Latency & Input Design

- **Scoped per-driver run-ahead:** Rather than blindly enabling global multi-frame run-ahead across arbitrary cores, `Shmupmame 6.0` applies bounded run-ahead only to sets where it removes internal lag without breaking gameplay side effects—explicitly adding **Raizing / 8ing** main sets: _Battle Garegga_ (`bgaregga`), _Armed Police Batrider_ (`batrider`, `batriderj`), and _Battle Bakraid_ (`bbakraid`, `bbakraidj`). The changelog notes this trades CPU performance for latency with "no side effects otherwise."
- **Reduced _Mars Matrix_ input delay:** Cuts one frame of input delay and adds an optional autosword mapping on button 2 (mirroring the Dreamcast port).
- **Toaplan sample audio backports:** Adds sample-based sound support for _Same! Same! Same!_, _Fire Shark_, _Vimana_, _Ghox_, and _Teki Paki_ (crediting `thundermame` and `BPzeBanshee` for renaming MAME `v143` functions to `v148`).
- **Cabinet-ready autofire ergonomics:**
  - Persists autofire settings **per game** rather than globally.
  - Displays autofire rates in **Hz** in addition to raw frame-delay counts.
  - Supports **independent autofire rates** for main buttons vs. custom buttons (critical for arcade shmups with separate shot/rapid/bomb cadences).
- **Artwork & set restoration:** Adds scanline overlays spaced every 4 lines and restores _1945k III_ and _G-Stream G2020_ (previously dropped in Shmupmame 4).

## Relevance to ROC Arcade Catalog (`#28437`) & Host ABI

1. **Per-cartridge bounded run-ahead metadata:** `Shmupmame 6.0` validates the design principle documented in [ROC Arcade run-ahead and frame-delay low-latency host spec](roc-arcade-run-ahead-and-frame-delay-low-latency-host-spec.md) and [libretro run-ahead & serialization quirk flags](libretro-run-ahead-and-serialization-quirk-flags-for-roc-arcade-abi.md): expose **verified safe run-ahead depth** as cartridge/manifest metadata (capped per game) rather than pushing raw frame counts onto players.
2. **Hz-native autofire controls:** Arcade players think in shots/sec (Hz), not frame-skip intervals—especially on mixed-refresh hardware (`54–60 Hz` CRTs, VRR displays, and 120 Hz handhelds). Persisting per-game Hz autofire independently for primary vs. secondary buttons is a clean, low-complexity win for ROC Arcade's input layer (see [arcade input-to-photon latency budget](arcade-input-to-photon-latency-budget-for-roc-arcade.md)).
3. **Fork-maintenance trade-off:** Legacy shmup forks historically lag upstream MAME sound/CPU accuracy or carry old driver patches (note the `v143`→`v148` function rename work still carried in `6.0`). Prefer upstreamable core accuracy + host-side preemptive frames (compare [RetroArch run-ahead vs. FPGA latency](retroarch-runahead-preemptive-frames-vs-fpga-hardware-latency-2026.md) and [MiSTer FPGA vs. software emulation](mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)).

## Godot `4.9-dev1` Milestone Marker (Dec 23, 2026)

Source: [Godot Engine Download Archive](https://godotengine.org/download/archive/).

- **`4.8-stable`** shipped December 10, 2026 (already covered in [Godot 4.8 Dec 2026 refresh](godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)).
- **`4.9-dev1`** opened the `4.9` development cycle on **December 23, 2026** (13 days after `4.8-stable`). No breaking migration checklist is published yet; track `4.9-dev` builds for any `4.9` editor/Android/rendering deltas once beta notes land.

## Related Catalog Entries

- [MAME 0.285–0.289 & FBNeo / Fightcade 2026](mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
- [HBMAME 0.289.8 native macOS Metal, RetroArch Metal 3D cores & N2 Bevy Editor 0.1.4 Alpha](hbmame-0289-8-native-macos-metal-retroarch-metal-3d-cores-and-n2-bevy-editor-014-alpha-dec-2026.md)
- [Toaplan v2 & Raizing/8ing GP9001 arcade hardware architecture](toaplan-v2-and-raizing-8ing-gp9001-arcade-hardware-architecture-68000-dual-vdp-v25-hd647180-ymz280b-594hz-mister-fpga-k3-and-roc-arcade-lessons-2026.md)
- [CAVE CV1000 SH-3 danmaku arcade hardware](cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md)
- [RetroArch / libretro run-ahead, preemptive frames & frame delay](retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026.md)
- [ROC Arcade run-ahead & frame-delay low-latency host spec](roc-arcade-run-ahead-and-frame-delay-low-latency-host-spec.md)
- [libretro run-ahead & serialization quirk flags for ROC Arcade ABI](libretro-run-ahead-and-serialization-quirk-flags-for-roc-arcade-abi.md)
- [Arcade input-to-photon latency budget for ROC Arcade](arcade-input-to-photon-latency-budget-for-roc-arcade.md)
- [RetroArch run-ahead preemptive frames vs FPGA hardware latency](retroarch-runahead-preemptive-frames-vs-fpga-hardware-latency-2026.md)
- [MiSTer FPGA vs software emulation latency & cycle accuracy](mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
- [Godot 4.8 Dec 2026 docks, embedded 2D editing & Android SDK refresh](godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)

## Follow-Up Queue

1. **MAME `0.290` official release notes:** Audit full `0.290` release changelog once published (beyond the `Shmupmame 6.0` branch sync).
2. **`Seibu SPI` `YMF271` accuracy comparison:** Compare `Shmupmame 6.0`'s new `YMF271` sound core against upstream MAME `0.290` and FBNeo for _Raiden Fighters Jet_.
3. **Godot `4.9` dev→beta highlights:** Watch `4.9-dev2+` releases for rendering/WebGPU/Android changes impacting ROC Arcade tooling.
