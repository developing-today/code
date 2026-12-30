---
slug: mame-lua-plugin-and-chd-catalog-patterns-for-roc-arcade
title: "Applying MAME's Lua Plugin Hooks & CHD Hash-Pinned Packaging to ROC Arcade (#28437)"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md
  - arcade-input-to-photon-latency-budget-for-roc-arcade.md
  - bevy-019-bsn-headless-gltf-and-ggrs-022-for-roc-arcade-starter.md
  - ../software-tools/blake3-182-and-bao-tree-verified-streaming-chunk-groups-2026.md
  - ../protocols-standards/pod-picotron-object-data-cartridge-spec.md
---

# Applying `MAME`'s Lua Plugin Hooks & `CHD` Hash-Pinned Packaging to `ROC Arcade` (#28437)

## Executive Summary & Epistemic Classification

Scaling the 298-game `ROC Arcade` catalog (`#28437`) without bloating every cartridge's guest ABI requires borrowing two battle-tested preservation patterns from `MAME` (`0.285`–`0.289`) and `FBNeo`/`Fightcade`: (1) **host-side plugin hooks** (modeled on `MAME`'s `Hiscore Support`, `Input Macro`, `Game Play Timer`, and `Timecode Recorder` plugins) that attach high-score persistence, deterministic input-macro replay, and play-time telemetry cleanly outside guest game code; and (2) **hash-pinned, chunk-verifiable cartridge manifests** (adapting `CHD`'s hunk-level checksums and parent-delta packaging to `BLAKE3` / `bao-tree` outboards) so rollback netplay peers (`GGRS`/GGPO) and CI replay runners refuse to boot mismatched builds.

### Separation of Verified Facts, Vendor/Author Claims, and Speculation

- **Verified Facts (Primary Docs & CLI Manuals)**:
  - `MAME 0.289` ships built-in Lua plugins—including `Hiscore Support`, `Input Macro`, `Game Play Timer`, `Timecode Recorder`, `Autofire`, `Layout`, and `Off-Screen Reload Helper`—enabled via `plugins`, `pluginspath`, `homepath`, and `plugin.ini` (requiring a restart to toggle plugins) ([MAME 0.289 Plugins Docs](https://docs.mamedev.org/plugins/index.html)).
  - `MAME`'s `Input Macro` plugin stores per-system `.cfg` files under `<homepath>/inputmacro/<short_name>.cfg`, modeling macros as frame-timed step lists (`Delay` in emulated video frame intervals, `Duration` in frames, digital/analog input activations, `On release` behavior of `Stop immediately` vs. `Complete macro`, and `When held` behavior of `Loop` vs. `Prolong`) ([MAME Input Macro Plugin Docs](https://docs.mamedev.org/plugins/inputmacro.html)).
  - `chdman` (MAME's Compressed Hunks of Data manager) packs raw/HD/CD/LD media into hunk-framed archives supporting up to 4 compression codecs (`-c`), configurable hunk size (`-hs`), parent-child delta CHDs (`-ip`/`-op`), arbitrary metadata tags (`addmeta`/`dumpmeta` with optional `-nocs` checksum exclusion), and integrity verification via `chdman verify` (MD5/SHA-1) ([chdman Manual](https://www.mankier.com/1/chdman); [MAME `chdman.1` Source](https://github.com/mamedev/mame/blob/master/docs/man/chdman.1)).
- **Vendor / Community Claims**:
  - Preservation guides note that `CHD` typically compresses multi-track CD/disc images to roughly half their raw `.bin`/`.cue` size while remaining byte-for-byte lossless on extraction, though external sidecar files (such as PlayStation LibCrypt `.sbi` subchannel files) still sit outside the `.chd` container ([Recalbox CHDMAN Guide](https://wiki.recalbox.com/en/tutorials/utilities/rom-conversion/chdman)).
- **Speculation / Unverified Local Projections**:
  - Whether `ROC Arcade` host plugins should execute in an embedded Lua/Rhai sandbox versus compiled Rust host traits (with declarative TOML/JSON schemas for macros and timers) depends on whether third-party community cabinet builders need runtime scripting; for the core 298-game catalog, declarative host hooks + `BLAKE3` manifests avoid scripting-runtime overhead in Wasm builds.

## Architecture, History & Evolution

1. **Separating Host Services from Emulated/Guest State**: Historically, arcade emulators hardcoded high-score saving, cheat tables, and input recording directly inside C++ core loops, creating fragile per-game patches. `MAME` refactored these cross-cutting concerns into its Lua plugin API (`plugins/`), keeping machine drivers deterministic while allowing optional host plugins (`hiscore`, `inputmacro`, `timer`, `timecode`) to observe frame boundaries, memory regions, and input ports cleanly ([MAME 0.289 Plugins Docs](https://docs.mamedev.org/plugins/index.html)).
2. **From Loose ROM Sets to Hunk-Addressed Archives (`CHD` -> `BLAKE3`/`bao-tree`)**: `MAME`'s `CHD` format evolved to solve two problems for large arcade discs and hard drives: random-access decompression (fixed-size hunks instead of solid-archive full extraction) and cryptographic identity verification (`SHA-1` over data + metadata, with parent-delta sharing across clones). `ROC Arcade` cartridges are smaller Wasm/Roc artifacts plus sprite/audio asset packs, making `BLAKE3` content hashes (and `16 KiB` `bao-tree` outboards for streamed asset packs) a direct modern successor to `CHD`'s SHA-1 hunk model.
3. **Rollback Determinism (`FBNeo`/`Fightcade` -> `GGRS`)**: Competitive arcade netplay (`Fightcade`/`FBNeo` with GGPO) proved that rollback requires two strict invariants: (a) **identical build + asset hashes** on every peer before match start, and (b) **zero unserialized host-side mutation** of simulation state during rollback frames. Host plugins that inject input macros must inject them _before_ the deterministic input-log boundary, while telemetry (`Game Play Timer`) and `Hiscore` writes must observe only _confirmed_ (non-rolled-back) frames.

## Core Mechanics, Protocols & State Models

### Lightweight Host Plugin Hook Contract for `ROC Arcade`

Instead of expanding every game cartridge's Wasm/Roc ABI with persistence, macro, or analytics functions, the `ROC Arcade` host runtime exposes four narrow, opt-in hook points:

1. **Input-Filter Hook (Pre-Simulation / Pre-Netplay)**: Mirrors `MAME`'s `Input Macro` step machine (`delay_frames`, `duration_frames`, `on_release`, `when_held`, digital + analog channels) stored per-cartridge in `<homepath>/inputmacro/<cart_slug>.toml`. Macros expand into standard controller bitmasks/axes _prior_ to input-log serialization, so rollback netplay and replay files remain 100% deterministic (and competitive lobbies can disable macros via lobby policy bit).
2. **Confirmed-Frame Observer Hook (Post-Rollback Commit)**: Fires strictly when `GGRS`/host confirms a frame will no longer roll back. Drives `Game Play Timer` (active play vs. paused/menu frames) and `Timecode Recorder` markers for automated video/replay highlights without corrupting rollback state.
3. **Structured Hiscore / Save-Slot Hook**: Unlike `MAME`'s `hiscore.dat` (which pokes raw emulated RAM offsets), `ROC Arcade` cartridges already expose a deterministic state/score export slice; the host persists signed high-score records keyed by `(cart_slug, blake3_code_hash, ruleset_version)` so balance patches never mix incompatible leaderboards.
4. **Overlay / HUD Hook**: Renders optional cabinet bezels, hitboxes (when debug-enabled), or input history strips in the host compositor layer without touching guest framebuffer hashes.

### Hash-Pinned Cartridge Manifest (`BLAKE3` + Delta Asset Packs)

Borrowing `CHD`'s separation of immutable base images, parent deltas, and verified metadata:

```toml
schema = "roc-arcade-cart-v1"
slug = "example-arcade-game"
abi_version = "roc-arcade-abi-v1"
code_blake3 = "b3:..."        # Exact Wasm/native cartridge module hash
assets_blake3 = "b3:..."      # Root hash of immutable asset bundle (optional bao-tree outboard)
parent_assets_blake3 = ""     # Optional shared tileset/palette pack (CHD parent-delta analog)
ruleset_hash = "b3:..."       # Combined hash checked during rollback handshake
```

- **Rollback Handshake Gate**: Before a `GGRS` session starts, peers exchange `ruleset_hash` (covering `code_blake3 + assets_blake3 + deterministic_config`). Any mismatch aborts with a human-readable diff rather than silently desyncing at frame 42.
- **Metadata Exclusion Analog (`-nocs`)**: Non-gameplay cabinet metadata (box art, localized descriptions, controller diagram hints) is hashed separately from `ruleset_hash` so cosmetic catalog edits never break existing replays or netplay compatibility.

## Trade-Offs, Failure Modes & Mitigations

| Pattern                               | Benefit                                                       | Primary Failure Mode                                                        | Mitigation for `ROC Arcade`                                                                            |
| :------------------------------------ | :------------------------------------------------------------ | :-------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------- |
| **Host Input Macros**                 | Accessibility, training mode, deterministic automated testing | Desyncs or unfair advantage in ranked rollback netplay                      | Expand macros before input serialization; enforce `allow_macros=false` flag in ranked lobby handshake  |
| **Host Play Timer & Hiscore**         | Zero ABI bloat across 298 cartridges                          | Double-counting frames or saving dirty scores during rollback frames        | Trigger observers strictly on _confirmed_ frames; key scores by `ruleset_hash`                         |
| **Hash-Pinned Manifests**             | Zero silent build/asset drift across peers & CI               | Re-hashing large asset packs slows cold boot on low-end mobile              | Verify `code_blake3` at load + incremental `bao-tree` chunk verification on asset read                 |
| **Parent-Delta Asset Packs**          | Deduplicates shared fonts/SFX across catalog clones           | Missing parent pack breaks child cartridge launch (like missing CHD parent) | Enforce transitive parent closure in `id`/`iroh-blobs` fetch manifests                                 |
| **Embedded Lua vs. Declarative Host** | Lua enables arbitrary user plugins                            | Lua VM adds Wasm binary weight and sandbox attack surface                   | Keep core hooks native/declarative in Rust; gate optional Lua/Rhai scripting to desktop/cabinet builds |

## Cross-Platform, Wasm & Android Implications

- **Web / Wasm**: Shipping a full Lua C runtime inside a browser Wasm shell bloats bundle size and complicates CSP/memory limits. Implementing `Hiscore`, `Input Macro`, `Game Play Timer`, and `Timecode` as native Rust host traits with declarative TOML/JSON configs keeps the web shell tiny while preserving identical semantics across desktop, web, and mobile.
- **Android**: Mobile touch overlays benefit directly from `Input Macro`'s `Complete macro` and `Prolong` step semantics (turning multi-button arcade chords into single touch buttons for accessibility) and from chunk-verified `BLAKE3` asset streaming so Android storage isn't wasted unpacking monolithic archives.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Roc`**: Directly informs `#28437` and the 298-game `ROC Arcade` host runtime—keeping cartridge ABIs minimal, standardizing `ruleset_hash` handshakes for `GGRS` rollback, and enabling deterministic `Input Macro` smoke tests across all 298 games in CI.
- **`id`**: Stores and syncs cartridge manifests, high-score logs, replay `.rec` inputs, and parent-delta asset packs as content-addressed `BLAKE3` blobs over `iroh-blobs`.
- **`Fleet`**: Runs headless CI cabinet fleets executing deterministic `Input Macro` attract-mode and regression scripts across all 298 games, validating frame hashes and zero-desync replay invariants.
- **`Launchpad`**: Packages curated `ROC Arcade` cabinet collections with verified `BLAKE3` manifests and pre-configured controller/macro profiles for homelab/kiosk deployments.
- **`Super`**: Aggregates `Game Play Timer` telemetry, `Timecode` replay bookmarks, and verified high-score leaderboards into player/team dashboards.

## Verified Cross-Links

- [MAME 0.285–0.289 & FBNeo/Fightcade (2026): C++20, Lua Plugins, CHD Preservation & GGPO Netplay](mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
- [Arcade Input-to-Photon Latency Budget for `ROC Arcade`](arcade-input-to-photon-latency-budget-for-roc-arcade.md)
- [Bevy 0.19 BSN, Headless glTF & GGRS 0.22 for `ROC Arcade`](bevy-019-bsn-headless-gltf-and-ggrs-022-for-roc-arcade-starter.md)
- [BLAKE3 1.8.2 & `bao-tree` Verified Streaming Chunk Groups (2026)](../software-tools/blake3-182-and-bao-tree-verified-streaming-chunk-groups-2026.md)
- [POD (Picotron Object Data) Cartridge Spec](../protocols-standards/pod-picotron-object-data-cartridge-spec.md)

## Primary Citations

- [MAME Docs (`0.289`) — Plugins Reference](https://docs.mamedev.org/plugins/index.html)
- [MAME Docs — Input Macro Plugin](https://docs.mamedev.org/plugins/inputmacro.html)
- [MAME Docs — Timecode Recorder Plugin](https://docs.mamedev.org/plugins/timecode.html)
- [Manual — `chdman`: MAME Compressed Hunks of Data (CHD) Manager](https://www.mankier.com/1/chdman)
- [GitHub — `mamedev/mame` `docs/man/chdman.1`](https://github.com/mamedev/mame/blob/master/docs/man/chdman.1)
- [Recalbox Wiki — CHDMAN CD/Disc Conversion & Sidecar Limits](https://wiki.recalbox.com/en/tutorials/utilities/rom-conversion/chdman)
