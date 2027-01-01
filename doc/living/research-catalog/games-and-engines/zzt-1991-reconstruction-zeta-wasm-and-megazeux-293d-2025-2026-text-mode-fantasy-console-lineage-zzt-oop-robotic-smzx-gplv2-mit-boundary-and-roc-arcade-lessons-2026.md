# ZZT (1991), `reconstruction-of-zzt` / `Zeta` Wasm, and MegaZeux `v2.93d` (2025–2026): Text-Mode Fantasy-Console Lineage, `ZZT-OOP`, `Robotic`, SMZX, GPLv2/MIT Boundaries, and ROC Arcade Lessons (2026)

- **Lane**: Research Library Lane 1 — Games & Engines (`lane1-b221`)
- **Last verified**: 2026-12-31
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary targets**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, `id` (Wasm/Android), `Launchpad`, `Super`
- **Related catalog notes**:
  - [Decker `1.71` (2025–2026): MIT HyperCard Fantasy Platform, Lil Language, `lilt` CLI, HTML Cartridges, and Dirty-Rect Lessons for ROC Arcade and `id`](./decker-171-2025-2026-mit-hypercard-fantasy-platform-lil-language-lilt-cli-love-deck-html-cartridges-and-dirty-rect-lessons-for-roc-arcade-and-id-2026.md)
  - [PICO-8 `0.2.6`–`0.2.7` (2024–2026): z8lua Preprocessor Removal, Untrusted Cart Security Patch, P8SCII Outlines, and Splore Prefetch](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
  - [Lexaloffle Voxatron `0.3.5b`–`0.3.6`: Volumetric `128×128×64` Fantasy Console, `120Hz` Room Engine, and PICO-8/Picotron Origin](./lexaloffle-voxatron-035b-to-036-volumetric-128x128x64-fantasy-console-120hz-room-engine-vxc-vob-png-resource-tree-and-pico-8-picotron-origin-for-roc-arcade-2026.md)
  - [MEG-4 Fantasy Console and Soluna Sokol/Lua 2D Runtimes (2026)](./meg-4-fantasy-console-and-soluna-sokol-lua-2d-runtimes-2026.md)
  - [GB Studio `4.2`–`4.3.2` (2025–2026): GBVM Bytecode, Web MIDI Music Editor, Plugin Manager, and Cartridge Authoring](./gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md)
  - [GB Studio `4.3.3` (Dec 2026): Tilemap Debugger, Eject Web Template, and Music Tracker](./gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md)
  - [DOSBox Staging `0.81`–`0.83.1` (2024–2026): CRT Colour, VRR Presentation, Nuked-SC55, and Fixed Cycles](./dosbox-staging-081-to-0831-2024-2026-crt-colour-vrr-presentation-nuked-sc55-clap-and-fixed-cycles-for-roc-arcade-2026.md)
  - [86Box `v5.0`–`v6.0` (2025–2026): Low-Level x86 Preservation, Windows ARM64, and GPLv2 Boundary vs. DOSBox Staging](./86box-v50-to-v60-2025-2026-low-level-x86-preservation-windows-arm64-roland-dmca-takedown-bus-factor-and-gplv2-boundary-vs-dosbox-staging-for-roc-arcade-2026.md)
  - [EasyRPG Player `0.8.2` Haste (Dec 2026): `liblcf`, SDL3, Maniac Patch, OpenRTP, and GPLv3/MIT Boundary](./easyrpg-player-082-haste-dec-2026-liblcf-sdl3-maniac-patch-openrtp-and-gplv3-mit-boundary-2026.md)
  - [YNOproject (`YNOengine` / `YNOserver`): EasyRPG Wasm Multiplayer Overlay, Badges, and GPL/AGPL Boundary](./ynoproject-ynoengine-ynoserver-easyrpg-wasm-multiplayer-overlay-badges-and-gpl-agpl-boundary-for-roc-arcade-2026.md)

## Executive Summary

More than two decades before PICO-8, TIC-80, or WASM-4 coined the term "fantasy console," **ZZT** (Tim Sweeney, January 1991) and **MegaZeux** (Alexis Janson, 1994) established the core design pattern of the self-contained, constraint-driven Game Creation System (GCS): a fixed text-mode tile grid, an embedded world editor, a sandboxed message-passing scripting language (`ZZT-OOP` / `Robotic`), and single-file portable world cartridges (`.ZZT` / `.MZX`) ([The Reconstruction of ZZT](https://github.com/asiekierka/reconstruction-of-zzt); [Official MegaZeux GitHub](https://github.com/AliceLR/megazeux/)).

Both ecosystems remain actively preserved and shipping in 2025–2026 with crisp licensing boundaries relevant to **ROC Arcade (`#28437`)**:

1. **ZZT preservation stack (MIT)**: Adrian Siekierka (`asiekierka`) reverse-engineered the lost Turbo Pascal 5.5 source code into the MIT-licensed **[`reconstruction-of-zzt`](https://github.com/asiekierka/reconstruction-of-zzt)** (enabling modern mods such as **WeaveZZT** `Weave 2`/`Weave 3` while preserving exact binary quirks) and built **[`Zeta`](https://github.com/asiekierka/zeta)** (MIT), a tiny partial-DOS emulator compiling to Windows, Linux, macOS, and **HTML5/WebAssembly** (`zeta.js`) that powers instant in-browser playback across the [Museum of ZZT](https://preservingworlds.net/zzt.html).
2. **MegaZeux `v2.93d` (GPLv2+, Jun 2025)**: Maintained by Alice Rowan (`AliceLR`), MegaZeux `v2.93d` (released June 9, 2025; Emscripten rebuilt June 14, 2025 on Emscripten `3.1.73` + SDL2 to work around an upstream Emscripten filesystem regression) ships GPG-signed builds across desktop Linux/Windows/macOS/BSD/Haiku, **HTML5/Wasm**, **Android (`mzx293d-android.apk`, 5.93 MB)**, MS-DOS, Nintendo 3DS, Switch, and Wii ([`AliceLR/megazeux` Releases](https://github.com/AliceLR/megazeux/releases)).
3. **Direct ROC Arcade takeaway**: ZZT and MegaZeux demonstrate that **tiny deterministic grid-and-actor cartridges** (`.ZZT` boards of `60×25` CP437 tiles; `.MZX` boards + `vlayer` + `MZM` tile-block stamps) achieve 30+ years of forward compatibility, trivial Wasm/Android portability, and instant community remixability — provided the host enforces clean separation between **permissively licensed (`MIT`/`Apache-2.0`) cartridge specs/runtimes** and **GPLv2** legacy engine ports.

## 1. History & Evolution (1991–2026)

- **ZZT (Jan 1991, Tim Sweeney / Potomac Computer Systems -> Epic MegaGames)**: Written in Turbo Pascal 5.5 for MS-DOS and distributed as shareware with a built-in world editor (`E` from the title screen) and bundled documentation (`ZZT.DAT`, `DEMO.ZZT`), ZZT spawned thousands of community worlds preserved today at the **Museum of ZZT** ([The Reconstruction of ZZT](https://github.com/asiekierka/reconstruction-of-zzt); [Preserving Worlds — ZZT](https://preservingworlds.net/zzt.html)). Super ZZT (1992) expanded boards to `96×80` scrolling grids but saw far less community adoption than classic ZZT `3.2`.
- **Clean-room/Reverse-Engineered Preservation (2020–2026)**: Because Epic lost ZZT's original source code, Adrian Siekierka reconstructed a byte-accurate Turbo Pascal 5.5 source tree (`reconstruction-of-zzt`, MIT; with an experimental Free Pascal DOS/i8086 build path and `LZEXE` replacement notes as of May 2025) and created `Zeta` (MIT), removing the need for heavy general-purpose DOSBox configs to play ZZT in browsers ([`asiekierka/reconstruction-of-zzt`](https://github.com/asiekierka/reconstruction-of-zzt); [`asiekierka/zeta`](https://github.com/asiekierka/zeta)). Community editors such as **KevEdit** and engine forks such as **WeaveZZT** (`Weave 2`/`Weave 3`, used by modern games like *ZOZ* and *Weaver Pixel Twenty-Eight*) build directly on this MIT reconstruction ([Glorious Trainwrecks — ZZT](https://www.glorioustrainwrecks.com/taxonomy/term/5282)).
- **MegaZeux (1994–2026)**: Created in 1994 by Alexis Janson as an ambitious DOS successor to ZZT, ported to cross-platform C/SDL by Gilead Kutnick (`Exophase`) in 2005, and maintained through the `2.9x` era by Alice Rowan (`AliceLR`), Alistair Strachan, Lancer-X, Terryn, and Adrian Siekierka (`3DS` port) under **GPLv2-or-later** ([Official MegaZeux GitHub](https://github.com/AliceLR/megazeux/)). The latest stable release is **`v2.93d`** (June 9, 2025), distributed with *Caverns of Zeux* and archived alongside decades of games at [DigitalMZX](https://hb-app.store/switch/MegaZeux).

## 2. Architecture: Grid Data Model, Scripting VMs & Media

### ZZT (`3.2`) & `Zeta`
- **Fixed Text-Mode Tile Grid**: Classic ZZT boards are strictly **`60×25` tiles** (coordinates `(1,1)` to `(60,25)`), paired with a `20×25` HUD sidebar inside standard `80×25` DOS Code Page 437 (CP437) text mode ([ZZT File Format — Wiki of ZZT](https://wiki.zzt.org/wiki/ZZT_file_format); [Modern ZZT Editing With KevEdit](https://pokyfriends.com/blog/post/modern-zzt-editing-with-kevedit/)). Character `32` is reserved for empties/monitors/invisible walls.
- **Board Binary Layout & Stats**: Each board in a `.ZZT` world file starts with a little-endian `INT16LE` `BoardSize` header followed by run-length-encoded tile data and a table of stateful **stats** (active actors/objects with cycle rate, step vector, and embedded `ZZT-OOP` source text). Saving stats by using stateless terrain tiles instead of active objects is a foundational ZZT optimization ([ZZT File Format](https://wiki.zzt.org/wiki/ZZT_file_format); [KevEdit Guide](https://pokyfriends.com/blog/post/modern-zzt-editing-with-kevedit/)).
- **`ZZT-OOP` Cooperative Message Passing**: Objects execute a simple, line-oriented actor script (`ZZT-OOP`) supporting labels, message dispatch between objects, movement, and single-channel PC speaker audio. Because ZZT runs on a fixed cooperative tick loop, games are deterministic except where real-hardware timing/CPU-cycle ceilings matter (some modern WeaveZZT/ZZT 3.2 titles explicitly rely on `Zeta` or `DOSBox-X` max cycles rather than vintage 286/386 speeds; [Glorious Trainwrecks](https://www.glorioustrainwrecks.com/taxonomy/term/5282)).
- **`Zeta` Partial-DOS Emulation**: Rather than emulating a full PC BIOS, DMA, and sound card stack, `Zeta` implements *only* the minimal DOS/BIOS interrupt and text-video subset required by `ZZT.EXE` and `SUPERZ.EXE`, yielding a tiny WebAssembly bundle (`zeta.js`) suitable for embedding in static web pages ([`asiekierka/zeta`](https://github.com/asiekierka/zeta)).

### MegaZeux (`v2.93d`)
- **Expanded Text/Tile Engine & SMZX**: Retains the `80×25` text-mode aesthetic while adding customizable charsets, palettes, scrolling multi-screen boards, an offscreen **`vlayer`** canvas, **`MZM` (MZM1–3)** portable character+color block exports ([PNGCrushCS MZM Issue #1019, Nov 2026](https://github.com/Hawkynt/PNGCrushCS/issues/1019)), software **sprites** controlled via counters, and **SMZX** (Super MegaZeux) multi-color graphics modes (`set_screen_mode(1)`–`3`) alongside SDL2/OpenGL/GLSL shader renderers ([MegaZeux `config.txt`](https://github.com/MegaZeux/megazeux/blob/master/config.txt); [MegaZeux Context7](https://context7.com/alicelr/megazeux)).
- **Robotic Bytecode VM & Tracker Audio**: Replaces interpreted `ZZT-OOP` with **Robotic**, a bytecode-compiled scripting language with global/local counters, strings, expressions, and sprite/vlayer manipulation, paired with multi-channel module/tracker music (MOD/S3M/XM/IT/GDM) and digital sound effects.

## 3. Design Trade-offs, Failure Modes & License Boundaries

| Dimension | ZZT (`3.2`) + `Zeta` / `reconstruction-of-zzt` | MegaZeux `v2.93d` | Implications for ROC Arcade (`#28437`) |
| --- | --- | --- | --- |
| **License Boundary** | `reconstruction-of-zzt` & `Zeta`: **MIT** (note: original `LZEXE` compressor was historically non-free, though May 2025 notes indicate MIT source availability or UPX `--8086` replacement; [README](https://github.com/asiekierka/reconstruction-of-zzt)). | **GPLv2-or-later** ([GitHub](https://github.com/AliceLR/megazeux/)). | Do **not** statically link GPLv2 MegaZeux runtime code into permissive (`MIT`/`Apache-2.0`) Roc/Rust arcade hosts; keep GPLv2 players out-of-process or clean-room only. |
| **Cartridge Simplicity vs. Expressiveness** | Ultra-constrained `60×25` board, 16-color CP437, strict stat/memory ceilings force terse, instantly readable microgames. | Richer `vlayer`, sprites, SMZX 256-color modes, tracker audio, and Robotic counters — but far higher engine complexity and versioned legacy compat quirks. | ROC Arcade should adopt **ZZT-scale strict grid/entity budgets** for its starter microgame tier, plus optional sprite/layer extensions (like MegaZeux `vlayer`) for advanced cartridges. |
| **WebAssembly / Browser Failure Modes** | `Zeta` compiles cleanly to a small Wasm bundle (`zeta.js`) because it avoids full-PC hardware emulation. | `v2.93d` required an emergency **June 14, 2025 Emscripten rebuild** pinned to `Emscripten 3.1.73 + SDL2` after newer Emscripten broke filesystem support ([Releases](https://github.com/AliceLR/megazeux/releases)). | Verified real-world Wasm lesson: **never couple an arcade cartridge runtime to Emscripten POSIX filesystem APIs**; pass immutable cartridge bytes in memory (`&[u8]` / `ArrayBuffer`) across the host ABI. |
| **Security & Untrusted Cartridges** | `Zeta` sandboxes execution inside a minimal partial-DOS VM with no host filesystem escape. | Robotic supports file-access commands (`put "@file"`, save/load) that must be strictly sandboxed to a virtual per-world directory in web/multi-tenant hosts. | ROC Arcade's pure-functional Roc cartridge ABI (zero ambient filesystem/network capabilities) eliminates MegaZeux's host-FS sandboxing class of bugs by construction. |

## 4. Cross-Platform, Wasm & Android Implications

- **Browser / WebAssembly**: Both ecosystems prove that **text/tile-grid fantasy consoles are ideal Wasm citizens**. `Zeta`'s partial-emulation Wasm build embeds directly into Museum of ZZT pages with near-instant startup, while MegaZeux `v2.93d` ships an official Emscripten/SDL2 build (explicitly pinned to `3.1.73` for FS stability).
- **Android & Handhelds**: MegaZeux `v2.93d` ships an official **`5.93 MB` Android APK** (`mzx293d-android.apk`) alongside Nintendo 3DS (`2.76 MB`), Switch (`11.63 MB`), Wii (`7.7 MB`), and Raspberry Pi `armhf` `.deb` (`1.34 MB`) packages ([`AliceLR/megazeux` Releases](https://github.com/AliceLR/megazeux/releases); [Homebrew App Store](https://hb-app.store/switch/MegaZeux)). Its tiny footprint demonstrates that a text/tile + tracker-audio arcade shell can ship comfortably under 10 MB on Android (`id`) and low-power SBCs.
- **Deterministic Replay & Serialization**: Because every board state in ZZT/MegaZeux is an explicit 2D cell array plus a bounded actor/robot table, full state snapshots fit in tens of kilobytes — enabling trivial undo, rewind, rollback netcode, and automated headless CI playtests.

## 5. Concrete Relevance to ROC Arcade (`#28437`), `id`, and `Launchpad`

1. **Design a "Text/Tile Micro-Cartridge" Profile for ROC Arcade (`doc/roc-arcade-program/`)**: Model a minimal `60×25` or `80×25` CP437/custom-glyph tile-grid host profile in Roc (pure `init : Seed -> State`, `step : State, Input -> State`, `render : State -> TileGrid`) inspired directly by ZZT's clarity and MegaZeux's `vlayer` / `MZM` stamp concept.
2. **Adopt Memory-Only Cartridge Loading (Avoiding MegaZeux's Emscripten FS Trap)**: Pass cartridge blobs and save states as explicit byte buffers across the Roc/Rust/Wasm/Android ABI instead of POSIX file paths, preventing toolchain regressions like MegaZeux `v2.93d`'s Emscripten FS breakage.
3. **Preserve Strict MIT/Apache-2.0 Licensing**: Study `reconstruction-of-zzt` and `Zeta` (MIT) for partial-VM and tile-grid architecture patterns; treat MegaZeux (`GPLv2+`) strictly as an external reference or optional standalone launcher target, never as a linked library.

## 6. Follow-Up Research & Newly Queued Candidates

- **`Bitsy`** (Adam Le Doux — `8×8` pixel / `16×16` tile / 3-color narrative micro-engine exporting single-file HTML5 games)
- **`microStudio`** (Gilles Pommereuil — browser/PWA multi-language fantasy engine with collaborative editing and Wasm/Android export)
- **`LowRes NX`** (Timo Kloss — 16-bit BASIC fantasy console with 64-sprite / 2-BG-layer PPU and Wasm/iOS/desktop runtimes)
- **Sammy `Atomiswave`** (SH-4 / PowerVR2 ROM-cartridge arcade hardware vs. Sega NAOMI and Dreamcast conversion)
- **`EDuke32` / Build Engine** (Ken Silverman's 2.5D portal-sector renderer, CON scripting, and Polymost/Polymer)

## References

1. [GitHub — `asiekierka/reconstruction-of-zzt` (MIT Reconstruction of ZZT 3.2 Turbo Pascal 5.5 Source & Preservation Notes)](https://github.com/asiekierka/reconstruction-of-zzt)
2. [GitHub — `asiekierka/zeta` (MIT ZZT / Super ZZT Partial-DOS Emulator for Windows, Linux, macOS, and HTML5/Wasm)](https://github.com/asiekierka/zeta)
3. [Preserving Worlds — _ZZT_ (Museum of ZZT, `Zeta` In-Browser Emulation & Community Archive)](https://preservingworlds.net/zzt.html)
4. [Wiki of ZZT — _ZZT file format_ (`60×25` Boards, `INT16LE` `BoardSize`, Stats & `ZZT-OOP`, updated Mar 19, 2026)](https://wiki.zzt.org/wiki/ZZT_file_format)
5. [Pokyfriends — _Modern ZZT Editing With KevEdit_ (`(1,1)`–`(60,25)` Grid, Character 32 & Stat Budgets)](https://pokyfriends.com/blog/post/modern-zzt-editing-with-kevedit/)
6. [Glorious Trainwrecks — _ZZT Tag Archive_ (WeaveZZT `Weave 2`/`Weave 3`, *ZOZ*, *Weaver Pixel Twenty-Eight* & `Zeta` Timing Notes)](https://www.glorioustrainwrecks.com/taxonomy/term/5282)
7. [GitHub — `AliceLR/megazeux` (Official MegaZeux Repository, GPLv2+, Credits & Platform Support)](https://github.com/AliceLR/megazeux/)
8. [GitHub — `AliceLR/megazeux` Releases (`v2.93d` Jun 9, 2025, Emscripten `3.1.73` + SDL2 Rebuild Jun 14, 2025, Android APK & 3DS/Linux/RPi Assets)](https://github.com/AliceLR/megazeux/releases)
9. [GitHub — `MegaZeux/megazeux/blob/master/config.txt` (SDL2 Sprites, `vlayer`, and SMZX Mode Configuration)](https://github.com/MegaZeux/megazeux/blob/master/config.txt)
10. [Homebrew App Store — _MegaZeux `2.93d` for Switch_ (DigitalMZX Vault & GPLv2 Metadata)](https://hb-app.store/switch/MegaZeux)
11. [Open Shop Channel — _MegaZeux `2.93d` for Wii_](https://oscwii.org/library/app/megazeux)
12. [GitHub — `Hawkynt/PNGCrushCS` Issue #1019 (_MegaZeux `MZM` `MZM1–3` Board/vlayer Character + Color Export_, Nov 23, 2026)](https://github.com/Hawkynt/PNGCrushCS/issues/1019)
