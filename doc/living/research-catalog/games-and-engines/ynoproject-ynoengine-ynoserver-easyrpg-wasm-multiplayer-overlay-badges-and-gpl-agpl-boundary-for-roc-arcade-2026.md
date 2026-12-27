# YNOproject (`ynoengine`, `ynoserver`, `forest-orb`, `ynobadges`): EasyRPG WebAssembly Shared-World Multiplayer Overlay, Declarative Badges, and GPL/AGPL Licensing Boundaries for ROC Arcade (2026)

- **Lane**: Research Library Lane 1 — Games & Engines (`lane1-b077`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary targets**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, `id`, `Super`, `Launchpad`
- **Related catalog notes**:
  - [EasyRPG Player 0.8.2 "Haste" (Dec 2026): `liblcf`, SDL3, Maniac Patch, OpenRTP, and GPLv3/MIT Boundary](./easyrpg-player-082-haste-dec-2026-liblcf-sdl3-maniac-patch-openrtp-and-gplv3-mit-boundary-2026.md)
  - [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs, `wasmi` Handhelds, and Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [MAME 0.285–0.289 & FBNeo/Fightcade (2026): C++20, Lua Plugins, CHD Preservation, and GGPO Arcade Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [Solarus 2.0–2.1.4 (2025–2026): C++/Lua 2D ARPG Engine, Quest Archives, Launcher, and GPLv3 Boundary for ROC Arcade](./solarus-20-to-214-2025-2026-cpp-lua-2d-arpg-engine-quest-archives-launcher-and-gplv3-boundary-for-roc-arcade-2026.md)
  - [Wasm-First PWA Cartridge Delivery from Repsiman for ROC Arcade (Starter)](./wasm-first-pwa-cartridge-delivery-from-repsiman-for-roc-arcade-starter.md)
  - [Macroquad 0.4.16 & Miniquad 0.4.11 (2025–2026): Minimalist Rust Wasm/Android Host and Soundness Trade-Offs](./macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026.md)

## Executive Summary

The **Yume Nikki Online Project (`ynoproject`)** ([GitHub org](https://github.com/ynoproject)) demonstrates a battle-tested, actively maintained 2026 pattern for adding **shared-world multiplayer presence, chat, declarative achievements/badges, cloud save management, screenshot sharing, and community localization overlays** on top of unmodified single-player retro games compiled to WebAssembly. Rather than building deterministic lockstep or GGPO rollback netcode (which requires invasive input-frame synchronization and breaks on non-deterministic legacy RPG interpreters), YNOproject splits the stack into modular repositories:

1. **`ynoproject/ynoengine`** (C++, **GPL-3.0**): An Emscripten-only fork of [EasyRPG Player](https://github.com/EasyRPG/Player) compiling to `build/index.wasm` and `build/index.js`, adding multiplayer presence, sprite/tint/flash/sound synchronization hooks, and JSON/Emscripten runtime glue ([`ynoproject/ynoengine`](https://github.com/ynoproject/ynoengine)).
2. **`ynoproject/ynoserver`** (Go, **AGPL-3.0**): A WebSocket game server backend and HTTP API evolved from `gorilla/websocket`'s chat hub pattern, handling room/map presence, chat, accounts, rankings, schedules, and moderation ([`ynoproject/ynoserver`](https://github.com/ynoproject/ynoserver)).
3. **`ynoproject/forest-orb`** (JavaScript/HTML/CSS/PHP): The browser shell wrapping the Wasm `<canvas>` with modular UI features (`account.js`, `badges.js`, `badgepresetio.js`, `events.js`, `friends.js`, `locations.js`, `notifications.js`, `playerlist.js`, `preloads.js`, `rankings.js`, `report.js`, `savedata.js`, `schedules.js`, `screenshots.js`, `toast.js`) plus subdomain isolation for UGC screenshots and `wasm-feature-detect` pinning ([`ynoproject/forest-orb`](https://github.com/ynoproject/forest-orb)).
4. **Declarative content & metadata repos**: **`ynoproject/ynobadges`** (TypeScript badge definitions & CI validator checking internal game switches and variables without patching game ROMs/data; [`ynoproject/ynobadges`](https://github.com/ynoproject/ynobadges)), **`ynoproject/ynolocations`** (map/location metadata), **`ynoproject/ynotranslations`** (community i18n), **`ynoproject/ynopreloads`** (asset preload manifests), **`ynoproject/wikiwrapper`** (Go semantic wiki API), and **`ynoproject/buildscripts`** (reproducible Emscripten library build scripts).

For **ROC Arcade Catalog (`#28437`)**, YNOproject offers a clean blueprint for **ambient/social arcade lobbies and non-invasive badge/trigger systems** that can sit around any Wasm cartridge runtime — while also highlighting a critical **licensing boundary**: `ynoengine` (GPL-3.0) and `ynoserver` (AGPL-3.0) are study-only references for our MIT/Apache-2.0 Roc host and `id`/`Launchpad` backend unless isolated behind explicit copyleft-compliant service or process boundaries.

## 1. Architecture: Decoupling the Wasm Runtime, Relay Server, Web Shell, and Metadata

YNOproject separates concerns across four distinct deployment layers ([`ynoproject` GitHub organization](https://github.com/ynoproject)):

| Layer                         | Repository                                                                                                                              | Language & License    | Primary Responsibilities                                                                                                                                                                                                                                                      |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Wasm Runtime**              | [`ynoproject/ynoengine`](https://github.com/ynoproject/ynoengine)                                                                       | C++ (`GPL-3.0`)       | Emscripten-only EasyRPG Player fork (`index.wasm` + `index.js`); links `liblcf`, `SDL2`/`SDL3`, `Pixman`, `libpng`, `zlib`, `fmtlib`, `nlohmann_json`, plus optional FreeType2/HarfBuzz/audio decoders; bridges map state, player sprites, tint, flash, and sound sync to JS. |
| **Multiplayer Relay & API**   | [`ynoproject/ynoserver`](https://github.com/ynoproject/ynoserver)                                                                       | Go (`AGPL-3.0`)       | WebSocket hub (`gorilla/websocket` heritage) broadcasting per-map presence/chat/events plus backend API for accounts, rankings, schedules, reports, and UGC.                                                                                                                  |
| **Browser Shell**             | [`ynoproject/forest-orb`](https://github.com/ynoproject/forest-orb)                                                                     | JS / HTML / CSS / PHP | Canvas host (`gamecanvas.js`), asset preloader (`preloads.js`, `loader.js`), cloud/local save modal (`savedata.js`), badge/location/friend/ranking overlays, time-trial toast alerts (`toast.js`), player reporting (`report.js`), and i18n (`lang/*.json`).                  |
| **Declarative Content & Ops** | [`ynobadges`](https://github.com/ynoproject/ynobadges), `ynolocations`, `ynotranslations`, `ynopreloads`, `wikiwrapper`, `buildscripts` | TS / JS / Go / Shell  | Declarative achievement/badge triggers inspected from internal engine switches/variables with CI validation; location graphs; translation packs; preload lists; Emscripten dependency toolchain.                                                                              |

### Why Emscripten-Only & Presence-Overlay Multiplayer Works Here

- **Zero native port tax on the multiplayer fork**: `ynoengine` explicitly states it _"Builds for the emscripten target only"_ ([`ynoproject/ynoengine`](https://github.com/ynoproject/ynoengine)), letting upstream [EasyRPG Player](https://github.com/EasyRPG/Player) carry Android, console homebrew, and desktop SDL2/SDL3 packaging while YNOproject focuses purely on browser delivery and multiplayer hooks.
- **Presence overlay instead of deterministic lockstep**: Single-player RPG Maker 2000/2003 games were never authored for deterministic rollback. Syncing lightweight visual presence (coordinates, sprite sheets, tint, flash, sound cues) over a Go WebSocket relay gives players a shared social world without breaking original event scripts or requiring lockstep frame determinism.
- **Non-invasive badge/achievement triggers**: `ynobadges` defines badges declaratively against **internal engine switches and variables** (with a CI validation script checking plural forms of switches and variables; [`ynoproject/ynobadges`](https://github.com/ynoproject/ynobadges)). Original game assets remain untouched, and community contributors can add badges or translations via PRs without recompiling `ynoengine`.

## 2. Operational & Browser Engineering Patterns Observed in 2025–2026

Inspecting `ynoproject/forest-orb` and `ynoproject/ynoengine` activity through December 2026 surfaces several practical web-arcade engineering lessons ([`ynoproject/forest-orb`](https://github.com/ynoproject/forest-orb)):

1. **Pinning Wasm feature detection**: `forest-orb`'s `index.php` explicitly pinned `wasm-feature-detect` to a previous working version (`#797`, Nov 2026) — a reminder that unpinned CDN/npm browser-capability probes can silently break Wasm bootloaders for older mobile/desktop browsers.
2. **Subdomain separation for UGC & static assets**: `forest-orb` migrated loader, preload, ranking, and screenshot paths onto dedicated subdomains (`#773`, `#774`, migrating screenshot URLs from `server` to a `ugc` subdomain), isolating user-uploaded screenshots from authenticated app origins.
3. **Resilience to bot/WAF interstitials**: `forest-orb` tracks handling Cloudflare security checks (`#698`) when background fetches or WebSocket upgrades hit edge challenges — directly relevant if ROC Arcade serves Wasm cartridges and WebSocket presence relays behind Cloudflare.
4. **Input & UX guardrails around the Wasm canvas**: Issues like hiding chat during version splash screens to reduce lag, handling edge cases when no party member sprite is present (`#657`), preventing mojibake on emoji toggles (`#746`), fullscreen overlay buttons for badges/locations/screenshots, and age-warning chat gates (`#787`) show where real-world browser arcade shells spend maintenance effort.
5. **Reproducible Emscripten dependency buildscripts**: `ynoengine` relies on `EasyRPG/buildscripts` (`0_build_everything.sh` + `emsdk-portable` + `liblcf` built via `emconfigure` with `--disable-shared`) to produce static `index.wasm` + `index.js` artifacts ([`ynoproject/ynoengine`](https://github.com/ynoproject/ynoengine)).

## 3. Licensing & Governance Boundary (GPL-3.0 + AGPL-3.0 vs. MIT/Apache-2.0)

YNOproject's stack enforces strict copyleft boundaries that downstream forks explicitly document (e.g., [`YNOLarp-source/NOTICE.md`, Dec 12, 2026](https://github.com/YNOLarp/YNOLarp-source/blob/main/NOTICE.md)):

- **`ynoengine` (`GPL-3.0`)**: Derived from EasyRPG Player (`GPL-3.0`). Linking or compiling `ynoengine` into a monolithic ROC Arcade binary or proprietary host would trigger GPL-3.0 obligations for that combined work.
- **`ynoserver` (`AGPL-3.0`)**: Network-interaction copyleft; running a modified `ynoserver` as a hosted backend requires offering its complete corresponding source code to remote network users.
- **Clean-room takeaway for `developing-today/code`**: Do **not** copy code from `ynoengine` or `ynoserver` into our MIT/Apache-2.0 Roc host, `id`, or `Launchpad` backend. Instead, adopt the **architectural patterns** (declarative badge-trigger schemas over read-only guest state hooks, subdomain-isolated UGC screenshots, pinned Wasm capability detection, and lightweight WebSocket presence hubs) using our own clean-room Rust/Roc/Go implementations.

## 4. Concrete Relevance to ROC Arcade Catalog (`#28437`), `id`, `Super`, and `Launchpad`

| Pattern from YNOproject                             | ROC Arcade / `developing-today/code` Application                                                                                                                                                                       | Priority |
| --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------- |
| **Ambient presence overlay (non-lockstep)**         | Add an optional "Arcade Floor / Ghost Presence" mode for single-player ROC Arcade cartridges that cannot run deterministic rollback netplay, syncing only lightweight room/avatar/score state over WebSockets or NATS. | High     |
| **Declarative badge triggers (`ynobadges`)**        | Define a cartridge-agnostic JSON/TOML achievement & time-trial trigger spec reading read-only exported cartridge state counters/flags, validated in CI without modifying cartridge binaries.                           | High     |
| **UGC subdomain & `wasm-feature-detect` pinning**   | Serve ROC Arcade screenshots/replays from a separate UGC origin (`ugc.*`) and vendor/pin all browser Wasm capability checks inside our Nix/Cloudflare build pipeline rather than pulling floating CDN versions.        | Medium   |
| **Cloudflare WAF / WebSocket challenge handling**   | Ensure ROC Arcade's Wasm cartridge loader and presence socket gracefully detect HTML challenge interstitials and prompt re-verification instead of failing with cryptic Wasm instantiate errors.                       | Medium   |
| **Modular asset preload manifests (`ynopreloads`)** | Pair with Repsiman Wasm-first PWA delivery so large cartridge asset packs stream deterministically with progress UI before canvas boot.                                                                                | Medium   |

## References

1. [`ynoproject` — Yume Nikki Online Project GitHub Organization](https://github.com/ynoproject)
2. [`ynoproject/ynoengine` — EasyRPG-Based Emscripten Multiplayer Engine (GPL-3.0)](https://github.com/ynoproject/ynoengine)
3. [`ynoproject/ynoserver` — Go WebSocket Game Server Backend & API (AGPL-3.0)](https://github.com/ynoproject/ynoserver)
4. [`ynoproject/forest-orb` — Web Shell, Canvas Host, Save/Badge/Screenshot Overlays](https://github.com/ynoproject/forest-orb)
5. [`ynoproject/ynobadges` — Declarative Badge Triggers & Validator](https://github.com/ynoproject/ynobadges)
6. [`EasyRPG/Player` Releases & Build Requirements](https://github.com/EasyRPG/Player/releases)
7. [EasyRPG Blog — EasyRPG Player 0.8.1 / 0.8.1.1 / 0.8.2 Development News](https://blog.easyrpg.org/)
8. [`YNOLarp/YNOLarp-source` — `NOTICE.md` (GPL-3.0 / AGPL-3.0 Attribution Example, Dec 12, 2026)](https://github.com/YNOLarp/YNOLarp-source/blob/main/NOTICE.md)
