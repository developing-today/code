# ES-DE (`EmulationStation Desktop Edition`) `3.3`–`3.5.0`: Multi-System Frontend, `es_systems.xml`/`gamelist.xml` Layering, Dual-Screen Companion, and Android Licensing Boundary for ROC Arcade (2026)

- **Lane**: Research Library Lane 1 — Games & Engines (`lane1-b080`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary targets**: `doc/roc-arcade-program/`, ROC Arcade Catalog (`#28437`), multi-system launcher/shell metadata schema, Android handheld & dual-screen cabinet targets, NixOS/Nixpkgs packaging
- **Related catalog notes**:
  - [RomM (2026): Self-Hosted Retro Library, Save Sync, OIDC, and Zaparoo Integration](./romm-2026-self-hosted-retro-library-save-sync-oidc-and-zaparoo-integration.md)
  - [muOS `2612` Supernova, Pickles Libretro Host, Offline Cheevo Cache, and Performance Tiers (2026)](./muos-2612-supernova-pickles-libretro-host-offline-cheevo-cache-and-performance-tiers-2026.md)
  - [Linux Handheld CFW (2026): muOS Andromeda, Knulli Scarab, ROCKNIX, and PortMaster Packaging](./linux-handheld-cfw-2026-muos-andromeda-knulli-scarab-rocknix-and-portmaster-packaging.md)
  - [Zaparoo Core `v2.2.5`: Stateful NFC Tokens, ZapScript, and Handhelds (2026)](./zaparoo-core-v225-stateful-nfc-tokens-zapscript-and-handhelds-2026.md)
  - [Libretro and RetroArch Core ABI (2025–2026): `retro_serialize` Quirks, Run-Ahead Latency, and Arcade Frontend Patterns](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)

## Executive Summary

**ES-DE (`EmulationStation Desktop Edition`)** is the dominant cross-platform, controller-first multi-system game frontend as of late 2026, supporting **150+ game systems** across Linux (x86_64, AArch64, Steam Deck/SteamOS, RetroDECK), Windows, macOS, FreeBSD, Haiku, and Android ([ES-DE Official Site](https://es-de.org/)). Between `3.3` (Jul 2025) and **`3.5.0` / `3.5.0-65` (Sep 30, 2026)**, ES-DE matured into a generalized desktop/handheld launcher with four developments directly instructive for **ROC Arcade Catalog (`#28437`)**:

1. **Generalized Multi-Platform & NixOS Packaging (`3.4.1`–`3.5.0`)**: Removed all remaining legacy Raspberry Pi and CEC device-specific code, added **Linux AArch64 AppImage** builds, added explicit **RetroArch core find rules for NixOS and Nixpkgs**, and raised Android's target SDK to **API 36 (Android 16)** ([RetroDECK/ES-DE `CHANGELOG.md`](https://github.com/RetroDECK/ES-DE/blob/retrodeck-main/CHANGELOG.md); [Retro Replay `3.4.1`](https://retro-replay.com/es-de-version-3-4-1/)).
2. **Play Time Tracking, WebP/AV1 Media & Non-Blocking Events (`3.5.0`)**: Added Steam-style **play time tracking** and gamelist sorting, shifted `last played` timestamps to record **on return from a game** rather than at launch, added **WebP miximage generation** and **AV1 video playback** on Android/macOS, added TheGamesDB video scraping, and introduced **non-blocking browsing event scripts** to eliminate UI stutter while scrolling ([ES-DE Changelog](https://docs.es-de.org/changelog/); [RetroDECK/ES-DE `CHANGELOG.md`](https://github.com/RetroDECK/ES-DE/blob/retrodeck-main/CHANGELOG.md)).
3. **Dual-Screen Companion Pattern (`es-de-companion`)**: On dual-screen Android handhelds, the community-built **`ES-DE Companion`** app (recommended directly on `es-de.org`) replaced fragile per-event shell scripts with **real-time tailing of `es_log.txt`** to drive secondary-screen artwork, videos, game manuals, and an app dock ([`RobZombie9043/es-de-companion`](https://github.com/RobZombie9043/es-de-companion); [GBAtemp](https://gbatemp.net/threads/es-de-gets-companion-app-for-dual-screened-android-handhelds.678554/)).
4. **Open-Source Desktop vs. Partially Closed-Source Paid Android Split**: Desktop releases remain free under the **MIT license** (with copyright assignment to Northwestern Software AB for translations/contributions), whereas the **Android port is paid (~$5 / £4.50 one-time via Patreon, Samsung Galaxy Store, and Huawei AppGallery — not Google Play) and partially closed source**, forbidding APK redistribution ([ES-DE FAQ](https://docs.es-de.org/faq/); [ES-DE Translations](https://docs.es-de.org/translations/); [Galaxy Store](https://galaxystore.samsung.com/detail/org.es_de.frontend.galaxy)).

## 1. Architecture: Declarative Registry Layering & Media Pipeline

ES-DE separates **catalog topology**, **binary discovery**, and **user library state** into distinct XML layers so upgrades do not destroy local configuration ([ES-DE User Guide](https://docs.es-de.org/userguide/); [ES-DE FAQ](https://docs.es-de.org/faq/)):

- **`es_systems.xml` (System & Launch Contract)**: Maps each system directory name (e.g., `arcade`, `snes`, `gc`, `triforce`) to supported file extensions (such as `.acgame`/`.arcadedef` for arcade/MAME, `.amazon` for GameNative Amazon on Android) and a list of default + alternative emulators/launchers (selectable system-wide or per-game).
- **`es_find_rules.xml` (Host Binary Discovery)**: Decouples _which_ emulator is invoked from _where_ it lives on each OS — encoding Flatpak `systempath` rules, NixOS/Nixpkgs RetroArch core paths, macOS app bundles, Windows portable `Emulators/` directories, and Android package IDs.
- **`~/ES-DE/custom_systems/` (Upgrade-Safe Override Layer)**: User edits to bundled `es_systems.xml` or `es_find_rules.xml` are wiped on upgrade; ES-DE instead overlays `custom_systems/` and tags overridden entries with `(custom system)` in generated `systems.txt` / `systeminfo.txt` reference files.
- **`gamelist.xml` & Scraper Media Cache**: Stores per-system game metadata, favorites, play counts, play time (`3.5.0`), and media references scraped from **ScreenScraper** and **TheGamesDB** (boxart, screenshots, marquees, videos, PDF manuals, and composited PNG/WebP miximages).
- **Standalone & PC Game Launching (`3.3`+)**: Extended beyond ROMs to launch standalone desktop applications, Windows/Microsoft Store games, Steam libraries, and Android apps/ports ([RetroHandhelds `3.3`](https://retrohandhelds.gg/es-de-launches-version-3-3-and-adds-new-fucntionality/)).

## 2. Comparison: ES-DE `3.5.0` vs. RomM, Handheld CFW Frontends, and RetroArch

| Dimension                   | ES-DE `3.5.0` (Sep 2026)                                                                                                                   | `RomM` (Self-Hosted Web)                                        | `muOS` / `Knulli` / `ROCKNIX`                          | `RetroArch` UI (Ozone/XMB)                              |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------- | ------------------------------------------------------ | ------------------------------------------------------- |
| **Primary Role**            | Local controller-first multi-system launcher (does not bundle emulators or ROMs)                                                           | Self-hosted web library, save sync, OIDC, & Zaparoo trigger hub | Complete embedded Linux handheld OS + curated launcher | Unified Libretro runtime + built-in playlist UI         |
| **License & Android Story** | **MIT** on desktop; **paid & partially closed source** on Android (Patreon / Galaxy Store / AppGallery; target SDK 36, 64-bit Android 10+) | Open-source web app (browser/PWA on Android)                    | Open-source Linux CFW (handheld SBCs, not Android)     | GPLv3 (free, open-source across desktop & Android)      |
| **Discovery & Metadata**    | `es_systems.xml` + `es_find_rules.xml` (incl. NixOS/Flatpak) + `gamelist.xml` + built-in scraper                                           | Server-side IGDB/ScreenScraper DB + API + save sync             | CFW-managed ROM folders + ES/custom themes             | `.lpl` JSON playlists + Libretro core info + `rcheevos` |
| **Dual-Screen / Marquee**   | Via `ES-DE Companion` tailing `es_log.txt` (requires Debug Mode + browsing event toggles)                                                  | Web/API clients can subscribe to library state                  | Device-specific secondary-screen scripts               | No native dual-screen launcher companion                |

## 3. Verified Failure Modes, Cross-Platform Caveats & Lessons

1. **System-ID Naming Drift Across Frontends**: ES-DE retains historical system folder names that diverge from Batocera/Recalbox (e.g., `gc` vs. `gamecube`, `n3ds` vs. `3ds`), and themes from Batocera/Recalbox/RetroPie are silently ignored on startup unless explicitly ported to the ES-DE theme engine ([ES-DE FAQ](https://docs.es-de.org/faq/)).
2. **`noload.txt` & Orphaned Metadata Trap**: Enabling `Only show games from gamelist.xml files` bypasses `noload.txt` directory hiding and prevents the Orphaned Data Cleanup utility from pruning hidden directories until `noload.txt` is temporarily removed and ES-DE is reloaded ([ES-DE User Guide](https://docs.es-de.org/userguide/)).
3. **Synchronous Event Script Stutter -> Log-Tailing Workaround**: Early browsing event scripts blocked UI scrolling until `3.5.0` added `Run browsing events as non-blocking`. Meanwhile, `ES-DE Companion` abandoned shell scripts entirely in favor of reading `es_log.txt` — which works without script maintenance but forces users to keep **Debug Mode** enabled ([`RobZombie9043/es-de-companion`](https://github.com/RobZombie9043/es-de-companion)).
4. **Android Game Importer Edge Cases & Distribution Friction**: Prior to `3.5.0`, Android apps with malformed banner/logo assets or special filename characters (`:|"/\?*<>`) crashed or failed import ([`CHANGELOG.md`](https://github.com/RetroDECK/ES-DE/blob/retrodeck-main/CHANGELOG.md)). Distributing Android outside Google Play via Patreon/Galaxy Store also requires a self-service email resend flow and leaves Android users unable to audit or rebuild the APK from source.
5. **No WebAssembly / Browser Target**: ES-DE is a native C++/SDL/OpenGL desktop & Android binary (`81.79 MB` APK on Galaxy Store) with no Wasm build; web-first catalogs must look to `RomM` or custom Wasm/PWA shells.

## 4. Fact vs. Vendor Claim vs. Speculation

- **Verified facts**: ES-DE `3.5.0` / `3.5.0-65` released Sep 30, 2026 (Galaxy Store `81.79 MB` Oct 8, 2026); desktop MIT license with copyright assignment to Northwestern Software AB; Android port paid and partially closed source requiring 64-bit Android 10+ and targeting SDK 36 (Android 16); `es_systems.xml` / `es_find_rules.xml` / `custom_systems/` / `gamelist.xml` architecture; NixOS/Nixpkgs RetroArch core find rules and Linux AArch64 AppImage; play time tracking, WebP miximages, AV1 video codec, and non-blocking browsing events; `ES-DE Companion` `es_log.txt` sync mechanism.
- **Vendor/community claims**: Minimal-setup "up and running within minutes" onboarding and broad 150+ system theme coverage across official themes.
- **Speculation / open questions**: Whether ES-DE's Android port will eventually adopt a structured local IPC/broadcast API for dual-screen companions instead of requiring `Debug Mode` + `es_log.txt` tailing, and how cleanly ES-DE's `es_find_rules.xml` Nixpkgs paths track Nix flake profile layouts.

## 5. Concrete Relevance to ROC Arcade Catalog (`#28437`)

1. **Adopt 3-Layer Declarative Catalog Configs**: Keep ROC Arcade's **system definitions** (extensions, cartridge ABIs), **host runtime discovery rules** (explicitly supporting NixOS/Nixpkgs, Flatpak, Android intents, and Wasm runners), and **user library/play-time state** strictly separated so upgrades never overwrite user overrides.
2. **Design a First-Class Non-Blocking Event Bus from Day One**: Rather than spawning shell scripts or forcing dual-screen/marquee/Zaparoo companions to tail a debug log like `es_log.txt`, expose a lightweight, non-blocking structured event stream (`system_focus`, `game_focus`, `launch_start`, `launch_exit` with elapsed duration) so secondary displays and NFC/cabinet hardware stay synchronized at 60 Hz.
3. **Standardize Canonical System IDs & Return-Time Play Tracking**: Lock canonical system slugs early (with explicit alias tables for `gc`/`gamecube`, `n3ds`/`3ds`, `arcade`/`mame`) so `RomM`, Libretro, and ROC Arcade themes interoperate cleanly, and record `last_played` + play duration **on game exit** (as ES-DE `3.5.0` corrected) to avoid corrupting stats on failed launches.
4. **Keep Android Fully Open-Source & CI-Reproducible**: Unlike ES-DE's partially closed-source Android port, ROC Arcade's Android shell should remain open-source, target **Android 16 (SDK 36)** with 16 KB page alignment, and sanitize imported app names/icons against malformed assets and filesystem-reserved characters.

## References

1. [ES-DE Frontend Official Website (`3.5.0`, Sep 30, 2026)](https://es-de.org/)
2. [ES-DE Frontend Documentation — _Changelog_ (`3.5.0` / `3.5.0-65`)](https://docs.es-de.org/changelog/)
3. [RetroDECK/ES-DE — `CHANGELOG.md` (Play time tracking, WebP miximages, AV1, NixOS/Nixpkgs rules, AArch64 AppImage, Android SDK 36)](https://github.com/RetroDECK/ES-DE/blob/retrodeck-main/CHANGELOG.md)
4. [ES-DE Frontend Documentation — _User Guide_ (`es_systems.xml`, `es_find_rules.xml`, `gamelist.xml`, `noload.txt`)](https://docs.es-de.org/userguide/)
5. [ES-DE Frontend Documentation — _FAQ_ (MIT desktop vs. paid/partially closed-source Android, `custom_systems/`, system-name differences)](https://docs.es-de.org/faq/)
6. [ES-DE Frontend Documentation — _Translations & Licensing_ (MIT license, Northwestern Software AB copyright)](https://docs.es-de.org/translations/)
7. [Samsung Galaxy Store — _ES-DE Frontend_ (`3.5.0-65`, `81.79 MB`, Oct 8, 2026)](https://galaxystore.samsung.com/detail/org.es_de.frontend.galaxy)
8. [GitHub — `RobZombie9043/es-de-companion` (Dual-Screen Companion App & `es_log.txt` Sync)](https://github.com/RobZombie9043/es-de-companion)
9. [GBAtemp — _ES-DE gets companion app for dual-screened Android handhelds_ (Jan 2, 2026)](https://gbatemp.net/threads/es-de-gets-companion-app-for-dual-screened-android-handhelds.678554/)
10. [Retro Replay — _ES-DE Version 3.4.1_ (AArch64 Linux, Android Triforce/Xbox/Xbox 360, multi-user RetroArch, Sep 21, 2026)](https://retro-replay.com/es-de-version-3-4-1/)
11. [RetroHandhelds — _ES-DE Launches Version 3.3 and Adds New Functionality_ (Standalone PC/Steam games, Model 3, Jul 23, 2025)](https://retrohandhelds.gg/es-de-launches-version-3-3-and-adds-new-fucntionality/)
