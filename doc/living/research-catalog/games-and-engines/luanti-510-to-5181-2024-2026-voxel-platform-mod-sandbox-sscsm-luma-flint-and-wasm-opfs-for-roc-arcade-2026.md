# Luanti (`5.10`–`5.18.1`, 2024–2026): Open-Source Voxel Multi-Game Platform, Mod Sandbox Hardening, SSCSM, `Luma`/`Flint`, and `luanti-wasm` OPFS for ROC Arcade

- **Status**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)
  - [pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
  - [solarus-20-to-214-2025-2026-cpp-lua-2d-arpg-engine-quest-archives-launcher-and-gplv3-boundary-for-roc-arcade-2026.md](./solarus-20-to-214-2025-2026-cpp-lua-2d-arpg-engine-quest-archives-launcher-and-gplv3-boundary-for-roc-arcade-2026.md)
  - [romm-551-late-2026-refresh-five-browser-runtimes-webstation-streaming-hasheous-hash-sync-and-gamelist-export-2026.md](./romm-551-late-2026-refresh-five-browser-runtimes-webstation-streaming-hasheous-hash-sync-and-gamelist-export-2026.md)
  - [uzdoom-50-gzdoom-fork-zscript-mbf21-id24-security-fixes-and-gplv3-governance-for-roc-arcade-2026.md](./uzdoom-50-gzdoom-fork-zscript-mbf21-id24-security-fixes-and-gplv3-governance-for-roc-arcade-2026.md)
  - [wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)

## 1. Architecture & 2024–2026 Evolution (`5.10` -> `5.18.1`)

**Luanti** (formerly **Minetest**; LGPLv2.1 C++/Lua voxel game-creation platform) is one of the longest-running open-source **multi-game runtime + package-catalog (`ContentDB`)** platforms in existence ([Luanti Blog](https://blog.luanti.org/), [Luanti Changelog](https://docs.luanti.org/about/changelog/), [GitHub Milestones](https://github.com/luanti-org/luanti/milestones?state=closed)). Unlike a single-game engine, Luanti ships a thin client/server engine and delegates almost all gameplay, HUD/formspecs, items, and worldgen to sandboxed Lua games and mods fetched from **ContentDB** (`content.luanti.org`).

Following its rebrand from Minetest and shift to a disciplined 3-month release cadence, Luanti shipped nine major/point milestones between late 2024 and December 2026:

- **`5.10.0` (Nov 2024)**: Redesigned in-client ContentDB browser, **glTF** 3D model support, `gettext` translation support, and per-player object APIs ([Luanti Release Blog](https://blog.luanti.org/tags/release/)).
- **`5.11`–`5.14` (Feb–Oct 2025)**: Font overrides, redesigned input handling/controls, mapblock loading optimizations, and the return of structured release candidates (`5.14.0`, Oct 5, 2025) ([Luanti Release Blog](https://blog.luanti.org/tags/release/)).
- **`5.15.0` (Jan 24, 2026) & `5.15.2` Security Release (Apr 14, 2026)**: Added rendering performance gains, **dynamic shadows on Android**, and a Windows installer; `5.15.2` delivered an emergency security-only release patching **critical client and server vulnerabilities triggered by installing malicious mods locally** (affecting all prior versions `<= 5.15.1`) ([Luanti 5.15.2 Forum Announcement](https://forum.luanti.org/viewtopic.php?t=32443)).
- **`5.16.0` (May 2026) & `5.17.0` (Aug 20, 2026)**: Landed initial **SSCSM (Server-Sent Client-Side Modding)** skeleton code, `gameid` aliases for clean game renames, `LUANTI_GAME_PATH` / `LUANTI_WORLD_PATH` env vars (deprecating `MINETEST_*`), initial **gamepad support**, **Android user-data export**, checksum verification warnings for corrupted `builtin` files, and enforced **disallowing writes to mod directories** (mandating `core.get_mod_data_path()`), alongside critical client/server security fixes ([Luanti Changelog](https://docs.luanti.org/about/changelog/), [Luanti Blog](https://blog.luanti.org/)).
- **`5.18.0` (Oct 2026) & `5.18.1` (Dec 1, 2026)**: Added simultaneous multi-texture-pack loading, a Lua world-lighting customization API, read-only Android data-directory access, removed the `secure.enable_security` config setting (requiring an explicit CLI argument to disable the mod sandbox), and patched additional client vulnerabilities in `5.18.1` ([Luanti Changelog](https://docs.luanti.org/about/changelog/)).
- **Ecosystem Governance & CLI Tooling (Oct–Dec 2026)**:
  - **Oct 31, 2026**: Removed legacy `0.4.x` servers from the public server list due to unpatched critical vulnerabilities ([Luanti Blog](https://blog.luanti.org/)).
  - **Dec 5, 2026**: Announced **`Luma`** (CLI package and world manager for ContentDB) and **`Flint`** (formatter and linter for Luanti games and mods) ([Luma and Flint Announcement](https://blog.luanti.org/2026/12/05/luma-and-flint/)).
  - **Dec 2026**: Proposed establishing the formal **Luanti Organization** for long-term governance ([Luanti Blog](https://blog.luanti.org/)).

## 2. Design Trade-Offs & Failure Modes

- **Mod Sandbox Boundary vs. Local Untrusted Content**:
  - Luanti's multi-game catalog model means users routinely install untrusted games/mods from ContentDB. The `5.15.2`, `5.17.0`, and `5.18.1` security advisories demonstrate that a C++ host exposing a rich Lua API + file/schematic loaders (`core.load_schematic`) faces recurring sandbox-escape and crash bugs. Luanti responded by **eliminating `secure.enable_security` from config files** (so a malicious config or confused user cannot silently disable sandboxing), **forbidding writes into mod directories** (`core.get_mod_data_path()` separation), and **checksumming `builtin` scripts** at startup ([Luanti Changelog](https://docs.luanti.org/about/changelog/)).
- **Server-Authoritative Latency vs. Client-Side Modding (SSCSM)**:
  - Because Luanti runs game logic on the server, high-latency multiplayer feels sluggish for movement, HUDs, and particle prediction. Yet arbitrary client-side mods invite cheating and security escapes. Luanti's multi-release **SSCSM** effort (skeleton landed in `5.16`–`5.17`) is attempting to let servers push tightly sandboxed client scripts without trusting user-installed client mods—a hard architectural problem still incomplete as of `5.18.1`.
- **Single-Store Distribution Fragility (Aug–Sep 2026 Google Play DMCA)**:
  - On August 27, 2026, Luanti's Android app was pulled from Google Play after **Tracer AI filed a baseless DMCA takedown on behalf of Microsoft** alleging Minecraft copyright infringement (despite zero proprietary code or assets); the notice was rescinded and the app reinstated on September 8, 2026 ([Luanti Blog](https://blog.luanti.org/)). Even clean-room open-source multi-game hosts can suffer automated store-listing outages if Google Play is the sole distribution channel.

## 3. Cross-Platform, Wasm (`luanti-wasm`), Android & Packaging

- **WebAssembly / Browser Port (`paradust7/luanti-wasm`)**:
  - Compiles Luanti to Wasm via Emscripten with an illuminating browser-storage architecture ([paradust7/luanti-wasm](https://github.com/paradust7/luanti-wasm)):
    - **OPFS Single-File SQLite Volume (`?storage=volume`)**: Avoids per-file OPFS round-trip overhead (which stalls when unpacking worlds with thousands of files, especially on Firefox) by mounting a single OPFS file inside a dedicated worker (`volworker.js`) over shared memory, committing every 0.5s and on page hide/close, with background shrinking in 16 MiB increments once free space exceeds 25% (>= 32 MiB).
    - **Exclusive Single-Tab Lock (`lockworker.js`)**: Because Firefox permits only one exclusive OPFS sync access handle per file, a second tab detects the lock and refuses to corrupt the volume.
    - **Immutable Release-Versioned Data Packs**: Packs are fetched by release ID and tracked via `.ver`/`.files` manifests so engine upgrades replace only engine files while preserving player worlds.
    - **WebTransport / WSS Proxy (`paradust7/lwproxy`)**: Bridges browser clients to UDP/TCP game servers and ContentDB over port `7777` (WSS) or `7770` (WebTransport).
- **Android & NixOS**:
  - Official Android builds ship `arm64-v8a`, `armeabi-v7a`, `x86`, and `x86_64` APKs with dynamic shadows (`5.15`), user-data export (`5.17`), and read-only data-directory access (`5.18`). NixOS already tracks the upstream rename (`minetest` -> `luanti` with compatibility aliases) ([NixOS Release Notes](https://nixos.org/manual/nixos/stable/release-notes)).

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: Release dates and features for `5.10`–`5.18.1`, removal of `secure.enable_security`, `core.get_mod_data_path()` write restriction, `builtin` checksum warnings, SSCSM skeleton status, `0.4.x` server-list removal (Oct 31, 2026), `Luma`/`Flint` announcement (Dec 5, 2026), Aug–Sep 2026 Tracer AI/Microsoft Play Store DMCA takedown and reinstatement, and `luanti-wasm` OPFS/SQLite/WebTransport proxy architecture are verified directly from official Luanti blog/changelog/forum posts and the `paradust7/luanti-wasm` README.
- **Claims / Community Reports**: Browser playability and proxy latency characteristics for `luanti-wasm` come from the maintainer README and community game-night reports; Safari compatibility has historically lagged Chrome/Firefox.
- **Speculation / Forward-Looking**: Exact release target for production-ready SSCSM and formal incorporation timeline of the Luanti Organization remain open.

## 5. Concrete Relevance & Actionable Patterns for ROC Arcade (`#28437`) & `Launchpad`

1. **Enforce Immutable Cartridge Directories + Separate Save Paths from Day 1**:
   - Mirror Luanti `5.17`–`5.18`'s hard-won lesson: never allow cartridges/mods to write into their own install directory, never expose a user-editable config toggle that disables the capability sandbox (require an explicit developer CLI flag only), and verify checksums on host `builtin` assets at boot.
2. **Adopt `luanti-wasm`'s Single-File OPFS Volume + Exclusive Lock Pattern for Browser Arcade Saves**:
   - If ROC Arcade ships a WebAssembly host storing multi-file cartridge saves or assets in OPFS, avoid raw one-file-per-asset OPFS writes (which crater on Firefox) in favor of a single-file SQLite/archive volume in a dedicated worker with an exclusive lock handle and immutable release-ID asset packs.
3. **Ship Official CLI Package Manager & Linter Early (`Luma` / `Flint` Pattern)**:
   - Pairing the ROC Arcade Catalog (`#28437`) with a deterministic CLI installer/updater and static linter/formatter (checking cartridge manifests, schema bounds, and API deprecations) scales community authoring far better than an in-app browser alone.
4. **Resilient Multi-Channel Android Distribution for `Launchpad` / ROC Arcade**:
   - Luanti's Aug–Sep 2026 automated DMCA takedown proves Google Play cannot be a single point of failure; maintain signed reproducible APKs via GitHub Releases / F-Droid / self-hosted catalog alongside Play Store listings, and support Android user-data export (`5.17`) so players never lose saves during store disruptions.

## 6. Primary Citations

- [Luanti Official Blog (Releases, DMCA Notice/Reinstatement, Organization Proposal)](https://blog.luanti.org/)
- [Luanti Release Archive (`5.10`–`5.18`)](https://blog.luanti.org/tags/release/)
- [Luanti Official Changelog (`5.15`–`5.18.1`)](https://docs.luanti.org/about/changelog/)
- [Luma and Flint CLI Tools Announcement (Dec 5, 2026)](https://blog.luanti.org/2026/12/05/luma-and-flint/)
- [Luanti `5.15.2` Security Release Announcement (Apr 14, 2026)](https://forum.luanti.org/viewtopic.php?t=32443)
- [GitHub Milestones: `luanti-org/luanti`](https://github.com/luanti-org/luanti/milestones?state=closed)
- [GitHub: `paradust7/luanti-wasm` (WebAssembly/Emscripten Port, OPFS Volume & `lwproxy`)](https://github.com/paradust7/luanti-wasm)
- [NixOS Stable Release Notes (`minetest` -> `luanti` rename)](https://nixos.org/manual/nixos/stable/release-notes)
