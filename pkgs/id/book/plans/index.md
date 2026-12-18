# Project plans and execution status

Source: [`planning/roadmaps/id.md`](../../../../planning/roadmaps/id.md), [`pkgs/id/TODO.md`](../../TODO.md), [Roadmap, issue map and the design-record index](../design/roadmap-and-issue-map.md), [High-level roadmap](../design/high-level-roadmap.md), [Integrated implementation plan](../research/implementation-plan.md), and [Current ID issue map](../research/current-issue-map.md).

This chapter is the central consolidation index for active project plans, engineering execution waves, architectural readiness across ID's six core pillars and four product surfaces, and pre-release verification receipts inside [the ID book](../index.md). Earlier planning sources remain in place for provenance — the F-item tracking table in [`planning/roadmaps/id.md`](../../../../planning/roadmaps/id.md) and the 408-record archive index in [Roadmap, issue map and the design-record index](../design/roadmap-and-issue-map.md) stay authoritative for historical numbering — while this section tracks live cross-surface status in one place.

## Planning sources consolidated here

| Plan / backlog source | Primary scope | Role in consolidated plan |
| --- | --- | --- |
| [`planning/roadmaps/id.md`](../../../../planning/roadmaps/id.md) | Phases 0–14 (`F*` items) | Authoritative upstream F-item ledger and progress table (preserved verbatim) |
| [Roadmap, issue map and the design-record index](../design/roadmap-and-issue-map.md) | 408 `doc/` design records & epic map | Historical design coverage and epic lineage (`#2056`, `#9106`, `#5678`, `#5955`, `#6278`) |
| [High-level roadmap](../design/high-level-roadmap.md) | Cross-repo items 1–30 | Ecosystem-level dependency ordering across ID, Atlas, Fleet, Lab, and `mcpx` |
| [Integrated implementation plan](../research/implementation-plan.md) | Research-to-code workstreams | Acceptance criteria linking research syntheses to crate and app work |
| [Current ID issue map](../research/current-issue-map.md) | Live issue census & pickup queues | Current GitHub epic/wave DAG (including Focus Epic `#20785` and Super epic `#27657`) |
| [`pkgs/id/TODO.md`](../../TODO.md) | Local transport & crypto backlog | Long-term transport experiments and group-encryption hardening checklist |
| [Launchpad web, Android and audio architecture](launchpad-platform.md) | Web Worker, PWA, Android shell, audio | Unified specification of the pre-release Launchpad stack and audio pipeline |
| [Flagship apps, game engines and roster quality](flagship-apps-and-games.md) | 285-app roster & game engines | Playability upgrades, AI engines, canvas surfaces, and roster graduation criteria |

## Six core pillars status matrix

| Pillar | What is implemented and verified | Remaining high-leverage gaps |
| --- | --- | --- |
| **Graph engine & query** | Triple store (`graph_spo`, `graph_pos`, `graph_osp`), `JoinQuery` multi-graph joins with per-graph `GraphReadPolicy`, `LowDisclosure` zero-read guarantees, `KeysetCursorV2` snapshot stability, `GraphLiveSubBridge` (`id-store`), and SQLite FTS5 graph search in Launchpad (`/try/graph/api`) | Cross-device graph conflict resolution and durable `graph.read`/write integration in flagship productivity apps (`checklist`, `obsidian`, `notebook`) |
| **Local-first storage & offline sync** | `redb`-backed `id-events` (`id.events.store.v9`), `id-store` (`BlobObjectStore`, `GraphJournalStore`), offline IndexedDB/outbox queues in Launchpad web (`store/sw.js`), and atomic disk page cache (`LaunchGraph`) in Android Launchpad | Offline multi-writer merge UX across native/web/Android; upstream `id-core` transport-hop test restoration (`#27635`) |
| **Peer-to-peer communication** | Direct `/iroh-meta/3` and `/id-world/1` protocols, WebRTC peer rooms in `id-explorer`, `/try/pair/ws` `PairRelayRoom` fallback (`c1.<game>.<hex>`), hibernating `/try/community/stream` WebSockets, and `https_session_sse_handler` `resnapshot`/`gap_reset` framing in `id-web` + `world.ts` | End-to-end Playwright coverage for WebRTC/relay failover and offline outbox replay; native Android JNI/Rust bridge wiring |
| **Iroh networking & identity** | Ed25519 keys, invite/claim envelopes (`IDKEY`, `IDINV`), `iroh-blobs` + `iroh-docs` + `iroh-gossip` runtime, Launchpad publisher `idp_` SHA-256 tokens, and Android `irohRelayPing()` relay reachability check | On-device Android Keystore Ed25519 confirmation (`#22205`) and physical-device P2P holepunch validation (`#22141`) |
| **Local game engines** | `wasmtime` deterministic journal loop in `id-worlds`, `board-engine.mjs` iterative-deepening alpha-beta minimax for 6 classic boards (`connect-four`, `reversi`, `mancala`, `checkers`, `chess`, `shogi`), interactive 9×9 Shogi tabletop with piece drops/promotion, sample-accurate Web Audio rhythm engine, and HiDPI grid/track canvas renderer | Full multi-frame animation/physics loops inside Roc guests themselves and graduation of `<250 LOC` shallow games |
| **WASM & web builds** | 281 `roc-web-wasm`-capable manifests in `pkgs/id/apps/`, 284 packaged entries in Launchpad, `id-render` semantic v2 (`music-score`, `ambient-loop`, `spatial-source`, `AudioBus`, `Midi`/`Mml`), Web Audio bridge, PWA shell, and `id-explorer` Cloudflare Worker pre-release build pipeline | Restoring `pkgs/id/crates/id-preservation` fixture exclusion in `check-rust-module-reach.sh` and fixing `id-roc-game.yml` Rust CLI template toolchain pin |

## Four product surfaces summary

1. **Cloudflare pre-release Launchpad Worker (`pkgs/id-explorer/`)**: Live pre-release sandbox (`https://id-launchpad.developing-today.workers.dev`) hosting the `id` container image, D1/R2/SQLite-backed Store, FTS5 graph search, `/try/pair/ws` relay rooms, `/try/community/stream`, and 10-version rollback. Distinct from `pkgs/id/hosted-worker/`, which remains an undeployed local-only multi-tenant scaffold gated on `#2285` and `#3403` (see [The hosted edition](../concepts/hosted.md)).
2. **Launchpad website (`pkgs/id-explorer/`)**: Offline-capable PWA, unified Web Audio synthesizer & music score engine (`community/audio.mjs`, `player/audio-bridge.mjs`), categorized Store (`Examples & Fixtures` vs `Games`), `Cmd/Ctrl+K` graph search palette, mobile `#session-tabs`, and interactive Super/Club cabinets. See [Launchpad web, Android and audio architecture](launchpad-platform.md).
3. **Launchpad Android app (`pkgs/id/android/launchpad/`)**: Native Android shell hosting WebView `id.audio/v1` round-trip controls (`AudioPreferences`, `LaunchpadAudio`, `AudioBridge`), `irohRelayPing()`, flagship `Catalog` filter, atomic disk page cache (`LaunchGraph`), pinch-zoom `GraphActivity`, and automated `.github/workflows/id-launchpad-android-tests.yml` CI. See [Launchpad web, Android and audio architecture](launchpad-platform.md).
4. **Roc application roster (`pkgs/id/apps/`)**: 285 validated manifests (`282` `roc-world`, `2` `local-service`, `1` `roc-web-wasm`). Recent waves repaired broken manifests (`shogi`, `tunnel-digger`, `vector-tank`), synchronized `app-roster.md` and `packaged.json`, and upgraded flagship board, rhythm, and canvas titles while auditing remaining shallow apps. See [Flagship apps, game engines and roster quality](flagship-apps-and-games.md).

## Execution waves landed on `main`

| Wave | Scope delivered | Key verification summary |
| --- | --- | --- |
| Wave 1 | Repaired `shogi`, `tunnel-digger`, `vector-tank`, 15 `app.toml` manifests; regenerated 285-app roster & 284 packaged Store entries; added `id-hosted-worker-tests.yml` & `id-launchpad-android-tests.yml` | Roster consistency check green (`285` manifests); Store categorization split verified (`#27598`) |
| Wave 2 | Unified web audio bridge (`community/audio.mjs`, `player/audio-bridge.mjs`, `reach/`/`realms/`); synced Android `OfflineBundleTest` | `id-explorer` tests, Android CI, and `id-roc-game.yml` (7/8 jobs green) (`#27603`) |
| Wave 3 | Extended `id-render` semantic v2 & `id-core` `AudioSurface` (`music-score`, `ambient-loop`, `spatial-source`, `AudioBus`, `Midi`/`Mml`) | `id-render` (`153` pass), `id-platform-html` (`8` pass), and `id-core` audio/world tests (`#27607`) |
| Wave 4 | Android `id.audio/v1` WebView bridge, `irohRelayPing()`, flagship `Catalog` + `Games` filter, atomic `LaunchGraph` disk cache, pan/pinch-zoom `GraphActivity` | Android shell checks & GitHub Actions Android CI green (`#27615`) |
| Wave 5 | Launchpad `/try/pair/ws` `PairRelayRoom`, `/try/community/stream` + offline outbox, PWA Service Worker, SQLite FTS5 graph search, `Cmd/Ctrl+K` palette, mobile `#session-tabs`, 10-version rollback + `idp_` tokens | `id-explorer` suite (`477` pass, `0` fail, `4` skip), `esbuild`, Android shell checks (`#27620`) |
| Wave 6 | Iterative-deepening minimax engines (`board-engine.mjs`) for 6 board games, interactive 9×9 Shogi tabletop, sample-accurate `rhythm.mjs`, bespoke `grid-canvas.mjs` | `id-explorer` suite (`489` pass, `0` fail, `4` skip), `esbuild`, Android CI green (`#27669`) |
| Wave 7 | Multi-graph `JoinQuery` & `GraphLiveSubBridge` (`id-store`), `HeldSession::gap_before` SSE `gap_reset` (`id-web`), `world.ts` `gap_reset` resnapshot handling | `id-store --lib graph_` (`40` pass), `id-web --lib world_ws` (`45` pass), module reachability `OK (1033 files in 30 crates)`, `esbuild` green (`#27695`) |

## Pre-release deployments and follow-up tracking

Pre-release Cloudflare Worker deploys (`id-explorer-deploy.yml`), documentation book builds (`id-docs.yml`, `mcpx-docs.yml`), CI verification receipts, and deduplicated follow-up GitHub issues are recorded here upon completion of the Wave 9–10 deployment and triage pass.
