# OpenBOR v4.0 (Build 7533–8025) & FartsBOR (2026): BSD-3-Clause 2D Beat-'Em-Up Engine, `.pak` ABI Drift, Multi-Engine Libretro Dispatch & ROC Arcade Lessons

- **Lane**: Research Library Lane 1 — Games & Engines
- **Status**: Researched (2026-12-26)
- **Refs**: `#20785`, `#28437`
- **Applies To**: ROC Arcade Catalog (`doc/roc-arcade-program/`), cartridge archive & ABI versioning, multi-version host dispatch, Android/Linux/Wasm arcade runtimes

## 1. Executive Summary

**OpenBOR** (Open Beats of Rage, maintained at [`DCurrent/openbor`](https://github.com/DCurrent/openbor) under the permissive **BSD 3-Clause** license) is one of the longest-running 2D side-scrolling arcade beat-'em-up engines, powering decades of fan remakes and original belt-scroller games distributed as single-file `.pak` modules. Between `v4.0 Build 7530`/`7533` (December 31, 2023) and `Build 8025` (2026), upstream OpenBOR shifted from carrying legacy console port code toward **removing legacy console port cruft, refining engine architecture and build tools, and positioning OpenBOR as a royalty-free commercial 2D arcade engine** ([DCurrent/openbor README](https://github.com/DCurrent/openbor)).

For the **ROC Arcade Catalog (`#28437`)**, OpenBOR's most instructive engineering lesson in 2026 is not just its permissive BSD-3-Clause core or data-driven entity pipeline—it is its **multi-version `.pak` ABI fragmentation crisis** and how the community solved it in December 2026 with **[`zanac/FartsBOR`](https://github.com/zanac/FartsBOR)**. Because `.pak` archives lack a mandatory engine-ABI version header and OpenBOR builds (`3711`, `4153`, `6391`, `7555`, `7735`, `8025`, `8025_webm`) silently diverge in text commands, script builtins, and `openborconstant()`/`getentityproperty()` vocabularies, players had to juggle separate executables per game. FartsBOR solves this by bundling 7 core engine builds (and up to 36 additional historical builds from `4432` to `7530`) into one **libretro core** (`fartsbor_libretro`) and standalone SDL2 host that statically scans each `.pak`'s command and script vocabulary before boot, selects the oldest compatible build, falls back automatically on load error, and isolates saves/configs per engine version. Designing an explicit, machine-checked cartridge ABI header and indexed archive table into ROC Arcade from day one avoids paying that entire complexity tax later.

## 2. Architecture, Licensing & 2024–2026 Evolution

### Core Architecture & License Boundary

- **License**: **BSD 3-Clause ("New" or "Revised")** (`Copyright (c) 2003, Roel van Mastbergen & Senile Team; Copyright (c) 2004, OpenBOR Team`), permitting commercial, royalty-free distribution and static/dynamic embedding with attribution ([DCurrent/openbor LICENSE](https://github.com/DCurrent/openbor/blob/master/LICENSE)). Unlike GPLv3-bounded engines in our catalog (Solarus, UZDoom, OpenMW, OpenRA, ITGmania), OpenBOR's license imposes no copyleft barrier on proprietary or closed-host arcade shells.
- **Implementation Stack**: C/C++ core with SDL2 for desktop/mobile video and input, `gfxlib` for 2D sprite/palette/alpha-mask rendering, and `scriptlib` for OpenBOR's embedded C-like scripting engine (originally authored by uTunnels) ([OpenSourceGames OpenBOR entry](https://github.com/Trilarion/opensourcegames/blob/master/entries/openbor.md); [Debian DFSG NEW Queue Review, Nov 8, 2026](https://dfsg-new-queue.debian.org/reviews/openbor)).
- **Data-Driven Beat-'Em-Up Primitives**: Entities, animations, collision boxes (multiple hit/body boxes), attack types (`Burn`, `Freeze`, `Shock`, `Steal`, plus special engine damage types like `ATK_BOSS_DEATH`, `ATK_PIT`, `ATK_TIMEOVER`), movement constraints (`move_constraint`, `air_control`), and timing units (`DELAY_UNIT_CENTISECOND`, `MILLISECOND`, `DIRECT` logical ticks, with 64-bit delay flags where bit 63 marks infinite delay) are declared in plain text files (`models.txt`, `levels.txt`, per-entity `.txt`) and augmented by event-driven scripts ([openbor.h](https://github.com/DCurrent/openbor/blob/master/engine/openbor.h); [ChronoCrash Updates](https://www.chronocrash.com/forum/resources/openbor.1/updates)).
- **`.pak` Packfile Cartridge Structure**: A game module is distributed as a single `.pak` archive containing a `DATA/` tree (`BGS`, `CHARS`, `LEVELS`, `MUSIC`, `SCENES`, `SOUNDS`, `SPRITES`, plus `models.txt` and `levels.txt`), packed with `borpak` and unpacked with `paxplode` ([ChronoCrash File Operations Wiki, Aug 24, 2026](https://chronocrash.com/openbor/wiki/index.php/File_Operations)). OpenBOR checks loose files alongside the active packfile and stores per-module persistent data under a module-named subdirectory in `Saves`.

### 2024–2026 Release & Ecosystem Timeline

| Milestone | Date | Verified Details |
| --- | --- | --- |
| `v3.0 Build 6391` | 2018-08-21 | Long-lived "stable" baseline that a huge share of legacy `.pak` mods still target ([DCurrent/openbor Releases](https://github.com/DCurrent/openbor/releases)). |
| `v4.0 Build 7530` / `7533` | 2023-12-31 | First official `4.0` releases; `7533` later packaged for Debian (`4.0~b7533+dfsg.1-1`, reviewed Nov 8, 2026 in [Debian DFSG NEW Queue](https://dfsg-new-queue.debian.org/reviews/openbor)). |
| `v4.0 Build 7555` | 2024 | Rolling upstream snapshot (`DCurrent/openbor@b1676f97`) targeted by 2024 mods such as *Mighty Final Fight Forever* ([FartsBOR README](https://github.com/zanac/FartsBOR)). |
| `v4.0 Build 7735` | 2025 | Rolling upstream snapshot (`DCurrent/openbor@f64d63c2`) shipped with 2025 mods such as *Saint Seiya Sagas* ([FartsBOR README](https://github.com/zanac/FartsBOR)). |
| ES-DE OpenBOR macOS Support | 2026-04-10 | EmulationStation Desktop Edition (`ES-DE`) added macOS support for the `openbor` system alongside Linux AArch64 AppImage builds ([ES-DE CHANGELOG](https://github.com/RetroDECK/ES-DE/blob/retrodeck-main/CHANGELOG.md)). |
| `v4.0 Build 8025` & 2026 Cleanup | 2026 | Latest upstream snapshot (`DCurrent/openbor@787b6770`); upstream explicitly pivoted in 2026 to stripping legacy console port cruft and modernizing architecture/build tools for commercial and enthusiast creators ([DCurrent/openbor README](https://github.com/DCurrent/openbor); [FartsBOR README](https://github.com/zanac/FartsBOR)). |
| `FartsBOR` Multi-Engine Libretro Core | 2026-12-07 | Independent BSD-licensed fork bundling 7 main OpenBOR builds (`3711`, `4153`, `6391`, `7555`, `7735`, `8025`, `8025_webm`) + up to 36 optional builds (`4432`–`7530`) with static `.pak` vocabulary auto-detection ([FartsBOR GitHub](https://github.com/zanac/FartsBOR); [r/batocera release thread, Dec 7, 2026](https://www.reddit.com/r/batocera/comments/1yf0jux/fartsbor_one_retroarch_core_that_runs_every/)). |

## 3. Failure Modes, `.pak` ABI Drift & How FartsBOR Works

### Failure Modes Observed in Upstream OpenBOR

1. **Silent Cross-Build ABI Breakage**: OpenBOR `.pak` files do not declare a mandatory engine ABI version. Newer mods invoke commands, script functions, or constants rejected by older builds, while older mods rely on subtle physics/collision/script quirks that break or misbehave on newer `v4.0` builds ([FartsBOR README](https://github.com/zanac/FartsBOR)).
2. **Unindexed Packfile Lookups & Script Allocation Overhead**: Upstream `.pak` lookups degrade on large archives containing tens of thousands of sprite/audio files, and script `free()` plus unconditional platform scans add avoidable per-frame overhead. FartsBOR's `8025` engine optimizations explicitly address these with an **indexed `.pak` table**, **`O(1)` script `free()`**, and **skipping platform scans when no model defines platforms** ([FartsBOR README](https://github.com/zanac/FartsBOR)).
3. **Weak Asset Obfuscation vs. Open Archive Transparency**: Because `borpak`/`paxplode` and the `.pak` header structure are publicly known, ad-hoc attempts to obscure `.pak` files (e.g., custom `rot13` or header dword tweaks) are trivially bypassed by modified `paxplode` tools; upstream developers noted on ChronoCrash that true DRM would require closed-source encryption rather than format obscurity ([ChronoCrash OpenBOR 4.0 Thread](https://www.chronocrash.com/forum/threads/openbor-4-0.6789/page-6)).
4. **No Built-In Rollback Netcode**: Unlike Ikemen GO (`v1.0` rollback netplay) or FBNeo/Fightcade (GGPO), OpenBOR remains a local/couch co-op 2D arcade engine without deterministic rollback networking.

### FartsBOR's 4-Tier Engine Dispatch Architecture (Dec 2026)

[`zanac/FartsBOR`](https://github.com/zanac/FartsBOR) wraps upstream OpenBOR releases into both a libretro core (`fartsbor_libretro.so`/`.dll`/`.dylib`) and a standalone SDL2 binary (`fartsbor`) for Linux `x86_64`/`aarch64` and Windows, resolving `.pak` compatibility in four deterministic tiers:

| Tier | Mechanism | Behavior |
| --- | --- | --- |
| 1. Explicit Core Option | RetroArch per-game Core Option (`auto`, `8025_webm`, `8025`, `7735`, `7555`, `6391`, `4153`, `3711`) | Forces the selected engine build verbatim. |
| 2. Filename Tag | `[ob<engine>]` suffix before `.pak` (e.g., `MFF4ever [ob7555].pak`) | Boots the tagged build while still exposing the original virtual path (`Paks/MFF4ever.pak`) to self-inspecting mods. |
| 3. Pre-Boot Static Vocabulary Scan | `tools/gen_detect_tables.py` → `common/detect_tables.h` | Scans `models.txt`, `levels.txt`, referenced model/level files, script builtins, `openborconstant()`, `getentityproperty()`, `openborvariant()`, and `video WxH` syntax against per-engine extracted symbol tables. Picks the engine with the **fewest unknown symbols**; ties break toward the **oldest** build. Switches `8025` → `8025_webm` if `.webm` media is present. |
| 4. Load-Time Fallback | Error interception inside `retro_load_game()` | If the chosen build errors on an unknown command or invalid setting, retries newer builds first, then older builds, displaying the active build on screen and keeping per-engine save/config directories isolated. |

## 4. Cross-Platform, Android & WebAssembly Implications

- **Desktop & Retro Handhelds**: Upstream OpenBOR targets Windows, Linux (AppImage), macOS, and Android via SDL2; FartsBOR adds first-class Linux `x86_64` and `aarch64` (Raspberry Pi / RK3588 / Batocera) libretro builds so cabinet appliances can launch any `.pak` from one frontend entry ([FartsBOR r/batocera](https://www.reddit.com/r/batocera/comments/1yf0jux/fartsbor_one_retroarch_core_that_runs_every/)).
- **Android Commercialization**: Upstream maintainer Malik specifically maintains the Android port as a commercial distribution target for original-IP creators ([DCurrent/openbor README](https://github.com/DCurrent/openbor)), though Android SDL2 version pinning historically caused regressions (e.g., reverting unstable SDL2 builds in `v6297`).
- **WebAssembly Gap**: Neither upstream OpenBOR nor FartsBOR ships an official WebAssembly/browser target today; compiling a multi-engine C/SDL2 bundle into Wasm would bloat payload sizes unless only a single pinned engine build is compiled with Emscripten + OPFS for `.pak` streaming.

## 5. Concrete Relevance to ROC Arcade Catalog (`#28437`)

OpenBOR and FartsBOR provide five direct architectural guardrails for `doc/roc-arcade-program/`:

1. **Mandatory SemVer ABI Header in Every Cartridge**: Never ship an unversioned cartridge archive like `.pak`. Every ROC Arcade cartridge manifest should declare `cartridge_abi_version`, `min_host_version`, and required capability flags (e.g., `video.webm`, `audio.pcm`) so hosts can validate compatibility in O(1) without static heuristic scanning.
2. **O(1) Indexed Archive Directory**: Adopt an indexed archive directory (hash or sorted binary-search TOC at archive tail/header) from day one so cartridges with thousands of sprites and sound effects open assets in constant/logarithmic time—avoiding the linear `.pak` scan FartsBOR had to retrofit.
3. **Version-Isolated Save Namespaces**: Follow FartsBOR's per-engine save/config isolation pattern by keying persistent save directories by `(cartridge_id, abi_major)` so runtime upgrades never silently corrupt player saves.
4. **Data-Driven 2D Beat-'Em-Up Genre Template**: OpenBOR's clean separation of declarative entity/level/collision specs (`models.txt`, `levels.txt`, multi-box hit/hurt volumes, named attack-type IDs) from script hooks is a strong blueprint for a reusable Roc belt-scroller genre template in the ROC Arcade Catalog.
5. **Permissive Reference Implementation**: Because OpenBOR is **BSD-3-Clause**, its timing primitives (`DELAY_UNIT_*`, fixed logical ticks), collision-box data structures, and `FartsBOR`'s `tools/gen_detect_tables.py` compatibility-matrix testing pattern can be studied and adapted cleanly without GPLv3 license contamination.

## 6. Cross-References in `doc/living/research-catalog/games-and-engines/`

- [Ikemen GO v1.0 (2026): MIT Fighting Arcade Engine, ZSS/Lua, Vulkan, Rollback Netplay & Android](./ikemen-go-v10-2026-mit-fighting-arcade-engine-zss-lua-vulkan-rollback-netplay-and-android-for-roc-arcade-2026.md)
- [Batocera Linux v43 Glasswing to v44 Malachite: Wayland/labwc, Lightguns & Cabinet Appliance Architecture](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
- [ES-DE 3.3 to 3.5.0: Multi-System Frontend, gamelist.xml, Dual-Screen Companion & Android Licensing](./es-de-33-to-350-multi-system-frontend-gamelist-xml-dual-screen-companion-and-android-licensing-for-roc-arcade-2026.md)
- [MAME 0.285–0.289 & FBNeo/Fightcade (2026): C++20, Lua Plugins, CHD Preservation & GGPO Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
- [ScummVM 2026 CalVer (2026.1–2026.4): MetaEngine, OSystem, Event Recorder & Multi-Engine Preservation](./scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)
- [Solarus 2.0–2.1.4 (2025–2026): C++/Lua 2D ARPG Engine, Quest Archives, Launcher & GPLv3 Boundary](./solarus-20-to-214-2025-2026-cpp-lua-2d-arpg-engine-quest-archives-launcher-and-gplv3-boundary-for-roc-arcade-2026.md)
- [SDL3 3.2–3.4: SDL_GPU (Vulkan/D3D12/Metal) & Android JNI Pinning (2026)](./sdl3-32-to-34-sdl-gpu-vulkan-d3d12-metal-and-android-jni-pinning-2026.md)

## 7. Primary Sources

- [DCurrent/openbor — GitHub Repository & 2026 Roadmap](https://github.com/DCurrent/openbor)
- [DCurrent/openbor — BSD 3-Clause LICENSE](https://github.com/DCurrent/openbor/blob/master/LICENSE)
- [DCurrent/openbor — Releases (`v6391` through `v7533`)](https://github.com/DCurrent/openbor/releases)
- [DCurrent/openbor — `engine/openbor.h`](https://github.com/DCurrent/openbor/blob/master/engine/openbor.h)
- [zanac/FartsBOR — Multi-Engine OpenBOR Libretro Core & Standalone Host](https://github.com/zanac/FartsBOR)
- [r/batocera — FartsBOR Release Announcement (2026-12-07)](https://www.reddit.com/r/batocera/comments/1yf0jux/fartsbor_one_retroarch_core_that_runs_every/)
- [ChronoCrash OpenBOR Wiki — File Operations (2026-08-24)](https://chronocrash.com/openbor/wiki/index.php/File_Operations)
- [ChronoCrash — OpenBOR v4.0 Updates](https://www.chronocrash.com/forum/resources/openbor.1/updates)
- [Debian DFSG NEW Queue — Review of `openbor 4.0~b7533+dfsg.1-1` (2026-11-08)](https://dfsg-new-queue.debian.org/reviews/openbor)
- [ES-DE CHANGELOG — macOS OpenBOR Support (2026-04-10)](https://github.com/RetroDECK/ES-DE/blob/retrodeck-main/CHANGELOG.md)
