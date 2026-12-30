# Launchpad web, Android and audio architecture

Source: `pkgs/id-explorer/` (`src/`, `player/`, `community/`, `store/`, `platforms/`, `system/`, `super/`, `graph/`, `scripts/`), `pkgs/id/android/launchpad/`, and `pkgs/id/crates/{id-render,id-core,id-platform-html}/`.

This chapter documents the unified pre-release architecture spanning the Launchpad Cloudflare Worker and web application, the Launchpad Android shell, and the cross-platform Web Audio / semantic audio stack. For deployment gating of the separate multi-tenant Worker scaffold, see [The hosted edition](../concepts/hosted.md) and [Release and rollout](../development/release-and-rollout.md).

## Launchpad Worker and web application (`pkgs/id-explorer/`)

The pre-release Launchpad deployment runs on Cloudflare Workers (`https://id-launchpad.developing-today.workers.dev`) paired with the bundled `id` server container image (`v1`) and client modules under `pkgs/id-explorer/`:

- **Progressive Web App & offline caching**: `store/sw.js` (`id-launchpad-shell-v11`) and `store/manifest.webmanifest` provide offline shell caching and installable app metadata for `/try/store/`, `/try/player/`, and `/try/graph/`, with dynamic bypass prefixes verified in real headless Chromium (`test/launchpad-pwa-relay-e2e.test.mjs`, `#29333`).
- **Graph full-text search & discovery**: `GET /try/graph/api?q=<query>` queries SQLite FTS5 indexes over packaged apps, metadata, and public graph nodes; `/.well-known/id-graph` exposes the node's public graph descriptor; `Cmd/Ctrl+K` opens the interactive command and graph search palette across desktop and mobile.
- **Peer-to-peer rooms & relay fallback**: Direct WebRTC data channels upgrade cleanly with `PairRelayRoom` WebSocket relay fallback (`/try/pair/ws`, encoded invite/room tokens `c1.<game>.<hex>`), enabling two browser or mobile peers to exchange board moves, chat, and session events across NATs. Recursive peer teardown fires `onEmpty` exactly once (`#27937`, covered by `test/pair-relay.test.mjs` and real Chromium failover E2E in `test/launchpad-pwa-relay-e2e.test.mjs`, `#29333`).
- **Per-actor private event stream & offline outbox**: `/try/community/stream` shards hibernating Durable Object WebSockets per actor (`private-stream:v1:<actorId>`) via async profile lookup with a 16-tab cap per actor, edge-isolated `POST /internal/private-stream/notify`, and `waitUntil` notify fan-out (`#27937`, covered by `test/private-stream.test.mjs`, `test/outbox-and-sw.test.mjs`, and real Chromium reconnect-flush E2E in `test/launchpad-pwa-relay-e2e.test.mjs`, `#29333`).
- **Publisher workflow & safe rollbacks**: SHA-256-hashed `idp_` publisher tokens authorize app updates (`pkgs/id-explorer/scripts/launchpad-publish.mjs`) while preserving a 10-entry `release_history` table for instant version rollback.
- **Responsive session ergonomics & ID Super cabinets**: Mobile viewports use `#session-tabs` for fast switching between active game cabinets, Store browse (`Examples & Fixtures`, `Cartridge machines`, `Platforms`, and `Games`, verified by `test/store-categories.test.mjs`), community activity, and live room panes. ID Super adds an optional persisted `Tap to walk` setting (`createTapWalk`, `#27928`) and edge-to-edge `#panel[open].cabinet-mode` + `?embed=cabinet` arcade launches (`#27929`, `#27939`).
- **ID/Roc app platforms vs cartridge machine consoles (`platforms/`, `system/`, `#32083`)**: Ordinary packaged ID/Roc catalog apps run on actual ID/Roc app platforms (`roc-web-wasm`, `roc-world`, `roc-html`, `roc-stdio`, and sibling presenters). Separately, Launchpad hosts 20 Epic `#31813` **cartridge machine / VM emulator consoles** at `/try/system/<id>/` (Contract #3 adapters under `pkgs/id-explorer/platforms/`, `runtimeKind: "cartridge-machine"`, `rocAppPlatform: false`) plus interactive previews under `/try/platforms/`. Cartridge machine consoles execute their own supported cartridge, story, or ROM formats with explicit compatibility scope disclosures and are never labeled or promoted as ID/Roc app platforms without `#21467` (`id-platform-conformance`) evidence.

## Launchpad Android shell (`pkgs/id/android/launchpad/`)

The Android Launchpad application bridges native Android capabilities with the web Player, Store, and Graph experiences:

- **Audio control round-trip (`id.audio/v1`)**: `AudioPreferences`, `LaunchpadAudio`, and `AudioBridge` synchronize mute/volume/music state bidirectionally between native Android preferences and the hosted WebView (`player/audio-bridge.mjs` & `community/audio.mjs`).
- **Native Iroh JNI bridge (`id.iroh/v1`)**: `org.developingtoday.id.NativeBridge` wraps the 9 exported `id-android-remote` JNI entrypoints (`nativeStart`, `nativeSnapshot`, `nativeStop`, `nativeValidateIdUri`, `nativeTouch`, `nativeFling`, `nativeText`, `nativeKey`, `nativeResize`; `#29615`) with safe `UnsatisfiedLinkError` guarding; `IrohRemoteBridge` exposes an origin-scoped `WebMessagePort` protocol (`MAX_SESSIONS = 4`, input validation, active session tracking/cleanup, relay fallback metadata when `.so` is absent) wired into `HostedActivity.java` and verified by `IrohRemoteBridgeTest.java` (`#29333`).
- **Relay reachability diagnostics**: `irohRelayPing()` probes configured Iroh relay endpoints directly from the Android shell to surface live transport health alongside Store and Peer controls.
- **Curated catalog & offline pages**: The flagship `Catalog` allowlist highlights vetted games and interactive utilities (`Games` filter) backed by `LaunchGraph`'s atomic disk page cache for instant cold-start offline browsing (`OfflineBundleTest` verified against synced assets).
- **Interactive graph navigation**: `GraphActivity` supports smooth pan and two-finger pinch-zoom gestures over the local graph view.
- **Continuous integration**: `.github/workflows/id-launchpad-android-tests.yml` verifies Gradle unit tests (including `IrohRemoteBridgeTest` and `LaunchpadAudioTest`), `test_publish.py`, and unsigned debug APK packaging (run `51287053620` `success`); `pkgs/id/android/check-android-shell.sh` validates shell invariants locally.

## Unified audio pipeline (Web Audio, Android, `id-render`, `id-core`)

Music and sound effects share a declarative contract from Roc / Rust core surfaces down to WebView and browser playback:

1. **Semantic schema (`id-render` v2 & `id-core`)**: `id_core::world_presentation` defines `AudioSurface`, `AudioBus` routing, and `Midi`/`Mml` sequence codecs, while `id_render::{semantic_v2,lower_semantic}` (and `id_core::world_presentation::semantic`) handle `"music-score"`, `"ambient-loop"`, and `"spatial-source"` elements, verified across `id-render` (`265` `#[test]` functions) and `id-platform-html` (`16` `#[test]` functions).
2. **Browser & WebView synthesis (`community/audio.mjs`, `player/audio-bridge.mjs`)**: A shared Web Audio synthesizer renders chiptune/procedural SFX (button taps, legal moves, captures, victories, tempo clicks) and background score loops across `reach/`, `realms/`, Store, and Player cabinets without requiring external audio codecs.
3. **Sample-accurate timing (`player/club/rhythm.mjs`)**: Rhythm-driven apps schedule audio clicks via `AudioContext.currentTime` lookahead scheduling decoupled from DOM repaint jitter.
4. **Native Android synthesis (`LaunchpadAudio.java`)**: Synthesizes 25 cues and 4 ambient themes (`harbor`, `arcade`, `cavern`, `parlor`) including a gentle fifth-harmonic pad voice (`phaseC`), streaming `AudioTrack` playback, and package-private `cueNames`/`synthesizeCue`/`synthesizeSpec`/`synthesizeMusicFrame`/`encodeWav` helpers covered by pure JUnit `LaunchpadAudioTest.java` (`#27941`).

## Completed hardening & future enhancements

- **Completed in Waves 11–26**: Per-actor `/try/community/stream` DO sharding (`#27937`), Worker/DO red-team security hardening ([#28161](https://github.com/developing-today/code/issues/28161) closed across `#28152`, `#28155`, `#28160`, `#28226`, `#28230`), Android `id.iroh/v1` JNI wrapper & headless-Chromium relay/PWA/outbox E2E suite (`#29333`, [#27713](https://github.com/developing-today/code/issues/27713) closed), and flagship app graph sync & conflict reconciliation (`#29363`, [#27712](https://github.com/developing-today/code/issues/27712) closed).
- **Future R&D**: Bundle compiled `libid_android_remote.so` ABI binaries in release APKs, add Bao chunk-tree streaming sidecars for `createVerifiedStream()`, and evaluate further `catalog` DO sharding under sustained load.

## Plaza, Web Wasm, and Stdio ABI Cross-References

Launchpad ID/Roc app platforms execute guest modules against the pinned platform ABI contracts (separate from the 20 non-Roc cartridge machine adapters with `rocAppPlatform: false`):

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`) used for line-oriented CLI/TUI execution.
