# RomM `5.5.1` (Late-2026 Refresh): Five Browser Runtimes, `webstation` Streaming, Hasheous Hash-First Sync, and ES-DE/Batocera `gamelist.xml` Export for ROC Arcade

- **Lane**: Research Library Lane 1 — Games & Engines (`lane1-b085`, refresh of prior RomM `4.x` note)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary targets**: ROC Arcade Catalog (`#28437`), self-hosted cartridge library & save-sync APIs, `launchpad` / `super` web-play and headless companion architecture, and AGPLv3 licensing boundaries
- **Related catalog notes**:
  - [RomM (2026): Self-Hosted Retro Library, Save Sync, OIDC, and Zaparoo Integration](./romm-2026-self-hosted-retro-library-save-sync-oidc-and-zaparoo-integration.md)
  - [ES-DE `3.3` to `3.5.0`: Multi-System Frontend, `gamelist.xml`, Dual-Screen Companion, and Android Licensing for ROC Arcade (2026)](./es-de-33-to-350-multi-system-frontend-gamelist-xml-dual-screen-companion-and-android-licensing-for-roc-arcade-2026.md)
  - [Ruffle Rust/Wasm Flash Preservation Runtime (2026): Stable Releases, AVM2 82% API, Ruffle Scanner, and Tracy Profiling](./ruffle-rust-wasm-flash-preservation-runtime-2026-stable-releases-avm2-82pct-api-ruffle-scanner-and-tracy-profiling-2026.md)
  - [RetroArch and `rcheevos` `1.2.1`: `rc_client`, RVZ Hashing, scRGB HDR, and CloudSync (2026)](./retroarch-and-rcheevos-121-rc-client-rvz-hashing-scrgb-hdr-and-cloudsync-2026.md)
  - [WASM-4 and Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs, `wasmi` Handhelds, and Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)

## Executive Summary

Between `v4.0` (July 2025) and **`v5.5.1`** (late 2026, **14.6k GitHub stars**, GNU AGPLv3), **RomM** (`rommapp/romm`) matured from a single-runtime web ROM shelf into a full multi-runtime retro library server and device-sync hub — recently added directly to **Batocera Linux** ([RomM `5.5.1` Docs](https://docs.romm.app/latest/reference/configuration-file/); [RomM Glossary](https://docs.romm.app/latest/reference/glossary/); [RomM Exports `5.4.0`](https://docs.romm.app/5.4.0/reference/exports/); [Servers@Home RomM 5.x Guide, Nov 4, 2026](https://wiki.serversatho.me/romm)).

Four concrete `5.x` architectural shifts directly inform ROC Arcade's (`#28437`) cartridge catalog, browser player, and cross-device save sync:

1. **Five Bundled In-Browser Runtimes + Headless Escape Hatch**: The default `rommapp/romm:X.Y.Z` image ships **EmulatorJS** (Wasm RetroArch + Netplay + IndexedDB ROM/BIOS/core caching + `auto_save_sync` + multi-disc batch bootup), **EasyRPG**, **Ruffle**, **js-dos**, and **FAKE-08** (PICO-8). Operators running native companion apps only can disable in-browser emulation via `DISABLE_EMULATOR_JS=true` ([RomM Glossary](https://docs.romm.app/latest/reference/glossary/); [RomM Config](https://docs.romm.app/latest/reference/configuration-file/)).
2. **Server-Side Emulator Streaming (`webstation`)**: For heavier consoles that Wasm/EmulatorJS handle poorly, RomM `5.x` launches native emulator containers on the host and streams them to the browser (`streaming:` config, migrating to `webstation`) ([RomM Glossary](https://docs.romm.app/latest/reference/glossary/)).
3. **Hash-First Catalog Matching (`Hasheous` & `Playmatch`)**: RomM `5.x` shifts primary identification from fragile filename parsing to **file-hash verification** against No-Intro, Redump, and TOSEC via **Hasheous** (`HASHEOUS_API_ENABLED=true`, zero account/key required, self-hostable via `HASHEOUS_API_URL`) and **Playmatch**, alongside ScreenScraper, IGDB, RetroAchievements (hash-based achievement lists + user progress), SteamGridDB (auto-skipping DMCA-locked grids since `5.2`), LaunchBox, Flashpoint, and HowLongToBeat ([Servers@Home Wiki](https://wiki.serversatho.me/romm); [RomM 2025 Year-in-Review](https://www.reddit.com/r/selfhosted/comments/1pwfhvg/romms_2025_yearinreview/)).
4. **Bidirectional Frontend Interop (`gamelist.xml` Export + Device Sync Protocol)**: `scan.gamelist.export: true` writes ES-DE/Batocera-compatible `gamelist.xml` files directly into platform folders, paired with built-in Batocera/RetroBat/ES-DE folder aliases, automatic save/memory-card sync, client tokens, WebSockets, OIDC, and HTTPS PWA installation ([RomM Config](https://docs.romm.app/latest/reference/configuration-file/); [RomM Intro](https://docs.romm.app/4.9.0/)).

## RomM `5.5.1` Architecture & ROC Arcade Design Mapping

| Subsystem | RomM `5.5.1` Mechanism | Known Operational / Design Caveats | ROC Arcade (`#28437`) Takeaway |
| --- | --- | --- | --- |
| **In-Browser Play & Caching** | Bundles 5 Wasm/JS runtimes (`EmulatorJS`, `EasyRPG`, `Ruffle`, `js-dos`, `FAKE-08`); caches ROMs/BIOS/cores in **IndexedDB** (`emulatorjs.cache.enabled: true`); operator defaults overridable per user | **Netplay nightly CDN caveat**: Enabling EmulatorJS Netplay fetches assets/localizations from `https://cdn.emulatorjs.org/nightly/...`, causing occasional 404s or untranslated strings | **Zero external nightly CDN dependencies** for ROC Arcade Wasm hosts; cache immutable content-addressed cartridges in OPFS/IndexedDB with version-pinned assets |
| **Native Container Streaming** | `streaming:` (`webstation`) runs native emulators in containers and streams video/input to browsers | Requires host GPU/container orchestration and WebSocket-capable reverse proxy (Caddy/Nginx) | Validates a clean two-tier ROC Arcade UX: instant local Wasm play for lightweight cartridges + optional homelab/Fleet streaming for heavy native titles |
| **Hash-First Catalog & Metadata** | Matches ROMs by file hash (`Hasheous` / `Playmatch`) before filenames; rebuildable `/romm/resources` media cache; RetroAchievements hash lookup | `MobyGames` API moved behind a paywall; SteamGridDB DMCA-locked grids require auto-skipping (`5.2+`) | Key every ROC Arcade catalog entry, save file, and achievement trigger by **immutable content hash (BLAKE3/SHA-256)** rather than filename |
| **Save & Device Sync** | `auto_save_sync: true` (or manual `Sync save` button), whole-memory-card sync (auto-ignored on cardless platforms like `ps3`/`switch`/`xbox`), per-user `Game Data` tab, client tokens & WebSockets | Reverse proxies must pass WebSockets; strict `config.yml` validation exits with code `3` if a dict block receives a scalar (`netplay: true`) | Keep ROC Arcade save sync per-user, hash-keyed, and explicit about binary save vs. ephemeral savestate boundaries |
| **Frontend Export & Licensing** | Exports `gamelist.xml` for ES-DE/Batocera; core server is **GNU AGPLv3** (umbrella tools GPLv3, docs CC0) | `atari800/` folder alias ambiguity between ES-DE/Batocera (`atari8bit`) and RomM requires explicit mapping | Treat RomM as an **interoperable external library/sync target** (via REST/WebSocket API or `gamelist.xml` export) rather than embedding AGPLv3 server code |

*Sources: [RomM `5.5.1` Configuration File](https://docs.romm.app/latest/reference/configuration-file/), [RomM Glossary](https://docs.romm.app/latest/reference/glossary/), [RomM Intro](https://docs.romm.app/4.9.0/), [Servers@Home RomM Guide](https://wiki.serversatho.me/romm).*

## Cross-Platform, Wasm & Android Implications

- **PWA + Companion-App Split**: RomM installs cleanly as an HTTPS PWA on phones and desktops while exposing a dedicated **Device Sync Protocol**, client tokens, and WebSockets for native handheld/OS frontends (Batocera, Playnite, RetroArch, ES-DE). ROC Arcade (`#28437`) can mirror this exact split: an offline-capable Wasm PWA for instant browser play plus a thin REST/sync client inside native Rust/Android hosts.
- **Operator-vs-User Layered Config**: RomM `5.x`'s layering — `config.yml` sets fleet/operator defaults for core options and controller mappings, while per-user overrides in-game take precedence — maps cleanly onto `launchpad` / `super` arcade deployments.

## Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`)

1. **Standardize Hash-First Cartridge & Save Identity**: Follow RomM `5.x`'s `Hasheous` lesson — never trust filenames for catalog metadata, saves, or achievements; key everything by immutable cartridge hash with rebuildable local artwork caches.
2. **Support `gamelist.xml` Export for Instant ES-DE / Batocera Cabinet Compatibility**: Generating standard `gamelist.xml` manifests alongside ROC Arcade's native catalog lets ROC Arcade cartridges appear seamlessly inside existing Batocera and ES-DE cabinets.
3. **Avoid External Nightly CDN Runtime Fetches**: Explicitly reject EmulatorJS-style runtime fetches from unpinned third-party nightly CDNs so ROC Arcade Wasm builds remain 100% reproducible, offline-capable, and Cloudflare/Nix-cache friendly.

## Verification & Source Classification

- **Verified facts**: RomM reached `5.5.1` (14.6k GitHub stars as of late-2026 docs); core app is GNU AGPLv3; default container bundles 5 browser runtimes (`EmulatorJS`, `EasyRPG`, `Ruffle`, `js-dos`, `FAKE-08`) with `DISABLE_EMULATOR_JS=true` option; supports IndexedDB ROM/BIOS/core caching, `auto_save_sync`, whole-memory-card sync, `webstation` emulator streaming, `Hasheous` hash-first matching (`HASHEOUS_API_ENABLED=true`, self-hostable `HASHEOUS_API_URL`), SteamGridDB DMCA auto-skip (`5.2+`), `scan.gamelist.export: true` for ES-DE/Batocera, OIDC, HTTPS PWA, and exits code `3` on malformed `config.yml` dictionary blocks; EmulatorJS Netplay loads some assets from `https://cdn.emulatorjs.org/nightly/...`; MobyGames API moved behind a paywall.
- **Speculation / synthesis**: Designing ROC Arcade's hash-first catalog, `gamelist.xml` exporter, and pinned-asset Wasm PWA cache modeled on RomM `5.x` lessons while respecting the AGPLv3 boundary.

## Primary Sources

- [RomM `5.5.1` Official Reference — Configuration File (`emulatorjs`, `streaming`, `gamelist.export`, `auto_save_sync`)](https://docs.romm.app/latest/reference/configuration-file/)
- [RomM Official Reference — Glossary (Five Browser Runtimes, `webstation`, PWA, `/romm/resources`)](https://docs.romm.app/latest/reference/glossary/)
- [RomM Official Reference — Exports (`5.4.0`, 14.6k Stars)](https://docs.romm.app/5.4.0/reference/exports/)
- [RomM Official Docs — Introduction & GNU AGPLv3 Licensing](https://docs.romm.app/4.9.0/)
- [Servers@Home Wiki — RomM `5.x` Setup, `Hasheous` Hash-First Matching & `5.2` DMCA Skip (Nov 4, 2026)](https://wiki.serversatho.me/romm)
- [Reddit `r/selfhosted` — RomM's 2025 Year-in-Review (`Hasheous`, `Playmatch`, Console Mode, Netplay)](https://www.reddit.com/r/selfhosted/comments/1pwfhvg/romms_2025_yearinreview/)
