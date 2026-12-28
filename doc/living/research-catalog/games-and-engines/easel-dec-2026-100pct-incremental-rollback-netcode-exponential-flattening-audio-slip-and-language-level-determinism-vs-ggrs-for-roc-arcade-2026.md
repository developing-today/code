# Easel (Dec 2026): 100% Incremental Rollback Netcode, Exponential Increment Flattening, 25 ms Audio Slip & Language-Level Determinism vs. GGRS / WASM-4 for ROC Arcade

> **Status**: Living Research Reference (`Lane 1 — Games & Engines`)
> **Verified**: 2026-12-28
> **Primary Targets**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, deterministic rollback netplay, audio/UI rollback resilience, and browser/mobile host runtimes
> **Related Catalog Entries**:
>
> - [GGPO Rollback Netcode: Determinism, Snapshot & Audio Costs (2026)](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md)
> - [GGRS & Wasm Deterministic Rollback Netcode (2025–2026): Safe Rust GGPO, State Checksums & Byte-Diff Desync Debugging](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)
> - [Lightyear `0.28` to `0.31`, Bevy `0.20` Replicon, Deterministic Late-Join & Aeronet WebTransport vs. GGRS for ROC Arcade (2026)](./lightyear-028-to-031-bevy-020-replicon-deterministic-late-join-aeronet-webtransport-and-jsonl-desync-tracing-vs-ggrs-for-roc-arcade-2026.md)
> - [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs, `wasmi` Handhelds & Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
> - [ROC Arcade GGRS + Matchbox WebRTC Rollback Netplay Spec](./roc-arcade-ggrs-matchbox-webrtc-rollback-netplay-spec.md)
> - [Zero-Internal-Lag Input Pipeline & Preemptive Frames for ROC Arcade](./zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade.md)

## Executive Summary

On **December 1, 2026**, [`Easel`](https://easel.games/blog/2026-dec-update) (a browser-hosted 2D multiplayer game programming language and runtime built by Made with Easel Ltd) shipped **100% incremental rollback netcode**—eliminating its fallback to full-world snapshots during severe lag spikes and lowering default input latency from **`60 ms` to `50 ms`** ([100% Incremental Rollback Netcode, Dec 1, 2026](https://easel.games/blog/2026-dec-update)).

Rather than bolting GGPO/GGRS onto an imperative game engine and forcing authors to hand-serialize every entity, physics body, and timer, Easel bakes rollback tracking directly into the **language runtime, physics engine, and UI tree**. That design choice closely parallels our **ROC Arcade** (`#28437`) thesis—where pure Roc game cartridges expose immutable `Model -> Event -> Model` transitions to a host platform—making Easel's December 2026 breakthroughs and production failure-mode fixes an unusually direct blueprint for our Roc Arcade host ABI:

1. **Exponentially Spaced Increment Flattening**: Easel compacts stacks of per-frame mutation logs in a single sequential scan (zero random-access lookups) into exponentially spaced rollback spans (`1, 2, 4, 8, 16, 32, 64, 128` frames), bounding snapshot memory logarithmically even across arbitrarily deep lag spikes ([Easel Dec 2026 Update](https://easel.games/blog/2026-dec-update)).
2. **100% Incremental UI Updates**: Because every rollback is tracked at fine-grained state-delta granularity, the UI layer updates only mutated or rolled-back widgets instead of rescanning the entire UI tree.
3. **Production Rollback Failure Modes Solved**: Easel documents four real-world failure modes that break naive rollback implementations—(a) rollback-induced event-queue memory leaks (`Hearing` queue unable to drain under packet loss), (b) browser-tab/laptop-lid **suspended monotonic stopwatches**, (c) server-side **preemptive rescheduling** of severely late inputs before they arrive (shrinking client rollback windows for phones), and (d) a configurable **`200 ms` default maximum rollback limit** in `[network]` of `easel.toml`.
4. **Audio Rollback Slip (`25 ms` Default) & Cross-Rollback Sound Matching**: When rollback reveals a sound effect should have started earlier, Easel's `slip` parameter plays the sound up to `25 ms` late rather than clipping its attack transient, paired with improved cross-rollback sound matching.

### Claim Classification

| Category | Grounding in This Report |
| :------- | :----------------------- |
| **Verified Primary Facts** | Dec 1, 2026 release date; exponential rollback span compaction (`1, 2, 4, 8, 16, 32, 64, 128` frames, single sequential scan); `60 ms` -> `50 ms` default input latency; `200 ms` default maximum rollback limit (`easel.toml` `[network]`); `25 ms` default audio `slip`; `Hearing` queue rollback memory leak fix; preemptive server rescheduling; suspended-stopwatch detection; `PlayerConfig` + URL-safe `Prim` serialization format; invite-only parties (`StartPartyIntent`/`LeavePartyIntent`), per-role chat rules, and removal of the `16 MB` project size cap ([Easel Dec 2026 Update](https://easel.games/blog/2026-dec-update)). |
| **Author / Vendor Claims** | Easel states "Only Easel does this" for language-integrated incremental rollback netcode, and claims "40 incremental snapshots spaced out like this" could cover 2000 years (illustrative $2^{40}$ frame-span math at 60 FPS, not a literal 2000-year production test) and "100% Fewer Memory Leaks (we hope)" after fixing the `Hearing` queue leak ([Easel Dec 2026 Update](https://easel.games/blog/2026-dec-update)). Independent third-party CPU/memory benchmarks comparing Easel's incremental flattening against GGRS full-state `memcpy` or WASM-4 64 KB linear-memory snapshots are not published. |
| **Architectural Hypotheses for ROC Arcade (`#28437`)** | Pure Roc cartridges already have value-level immutability with reference-counted copy-on-write (`Model` structural sharing). Combining Roc's persistent `Model` ring buffer with Easel's **exponentially spaced history retention**, **preemptive late-input rescheduling**, **suspended-stopwatch resync**, and **`25 ms` audio `slip` window** gives ROC Arcade incremental rollback semantics without writing a custom imperative mutation logger. |

## 1. Architecture: Language-Level Incremental Rollback & Exponential Flattening

Traditional rollback libraries (GGPO, Rust `ggrs`, RetroArch runahead/netplay) treat game state as an opaque byte blob. On every frame, the host allocates and copies the entire simulation state (`save_game_state`), and on a misprediction it overwrites the whole state (`load_game_state`) and re-simulates forward. That model works well for 64 KB fantasy consoles (`WASM-4`) or 2-player fighting games, but scales poorly for larger 2D worlds with rich UI trees, tilemaps, and dozens of active entities.

Easel's runtime tracks mutations underneath the language itself (including its built-in physics engine and UI system) and records **state increments** rather than full snapshots:

1. **Eliminating the Non-Incremental Fallback**: Prior to December 2026, Easel kept per-frame increments for normal lag, but fell back to full non-incremental rollback when a player lagged too far behind to avoid $O(N)$ memory blowup from storing $N$ separate increments.
2. **Single-Scan Stack Flattening**: The December 2026 breakthrough flattens a stack of $k$ consecutive increments into a single "super increment" in **one sequential scan** with no random-access lookups—avoiding both the $k	imes$ memory overhead and hash-map merge latency.
3. **Exponentially Spaced Retention (`1, 2, 4, 8, 16, 32, 64, 128...` frames)**: By compacting older increments into power-of-two spans, memory usage grows as $O(\log H)$ in rollback horizon $H$ rather than $O(H)$. Reaching back 128 frames requires only a handful of compacted increments rather than 128 full snapshots.
4. **Incremental UI Reconciliation**: Because UI nodes are driven by the same tracked state graph, rolling back a frame emits exact dirty-node deltas to the renderer instead of re-diffing the entire DOM/UI hierarchy.

## 2. Four Production Rollback Failure Modes Documented & Fixed

Easel's December 2026 engineering log highlights four subtle failure modes that repeatedly bite real multiplayer games in production:

| Failure Mode | Mechanism | Easel Dec 2026 Fix | Lesson for ROC Arcade (`#28437`) |
| :----------- | :-------- | :----------------- | :------------------------------- |
| **Rollback Queue Leak ("Shoveling Snow in a Snowstorm")** | Under packet loss, popping items from an internal event queue (`Hearing`) gets undone by repeated rollbacks, causing the queue to grow unboundedly until CPU/RAM collapses. | Fixed rollback semantics on the `Hearing` queue so drained events do not re-accumulate indefinitely across rollback cycles. | Keep all host-to-cartridge input/event queues strictly **outside** the rolled-back `Model` state; feed deterministic per-frame input slices by tick index rather than mutating a rolled-back queue. |
| **Suspended Monotonic Stopwatches** | Monotonic clocks (`performance.now()` / OS steady clock) are immune to NTP/DST jumps, **but pause when a browser tab is backgrounded or a laptop lid closes**, creating multi-second time rifts that stutter every peer's clock equilibrium. | Added explicit stopwatch-suspension detection and clock resynchronization so a backgrounded peer does not destabilize other players. | ROC Arcade's browser/Android/desktop hosts must detect `dt > max_frame_gap` (e.g., `visibilitychange` / suspend resume) and trigger fast-forward/state-resync rather than feeding a giant delta or starving peer lockstep. |
| **Mobile Memory Exhaustion from Late Inputs** | Holding deep rollback buffers while waiting for a severely lagging player's packet balloons client RAM on phones. | **Preemptive Rescheduling**: the server reschedules severely late inputs *before* they arrive, allowing every client to keep a smaller rollback window. | For ROC Arcade relays (`id`/Matchbox/WebRTC), add a server/host late-input cutoff that drops or reschedules inputs beyond the window so mobile WebView/Android clients cap RAM tightly. |
| **Unbounded Teleporting Chaos Under Extreme RTT** | Rolling back 400–800 ms of gameplay produces incoherent teleporting visuals that feel worse than added input delay. | Enforced a configurable **`200 ms` default maximum rollback limit** (`[network]` in `easel.toml`), paired with lowered **`50 ms` default input latency** (down from `60 ms`). | Expose `max_rollback_frames` (defaulting to ~`12` frames / `200 ms` at 60 Hz) and `input_delay_frames` (`3` frames / `50 ms`) in ROC Arcade's netplay manifest contract. |

## 3. Audio Rollback Slip, URL Serialization (`Prim`) & Social Primitives

- **Audio `slip` (`25 ms` default) & Cross-Rollback Sound Matching**: One of the hardest UX bugs in rollback netcode is audio stutter—either re-triggering the same gunshot 3 times on consecutive mispredictions or cutting off the crisp initial transient of a delayed hit sound. Easel's December 2026 release pairs improved cross-rollback sound matching with a configurable **`slip` parameter (default `25 ms`)**: if rollback discovers a sound should have started within the last `25 ms`, Easel plays it cleanly from the start instead of seeking mid-sample or dropping it.
- **`PlayerConfig` vs. Bookmarkable `Prim` URL Parameters**: Easel separates transient per-player handoff (`PlayerConfig`, which does not fragment matchmaking lobbies) from shareable/bookmarkable screen parameters (`Page` parameters supporting Numbers, Booleans, Symbols, Arrays, and Maps), encoded via a new compact, human-readable, URL-safe serialization format called **`Prim`**.
- **Party, Chat & Discovery Ergonomics**: Built-in `StartPartyIntent`/`LeavePartyIntent`, `InvitationLinkDisplay` for waiting screens, role/state-gated multiplayer chat (e.g., dead players muted or team-only channels), and built-in Discord online-player presence webhooks address the exact social scaffolding small arcade games usually skip.

## 4. Comparative Trade-Off Matrix: Rollback Architectures for ROC Arcade

| Dimension | `Easel` (Dec 2026) | `GGRS` + `Matchbox` (Rust / Wasm) | `WASM-4` (64 KB Fantasy Console) | Pure Roc Cartridge (`Model -> Event -> Model`) |
| :-------- | :----------------- | :-------------------------------- | :------------------------------- | :--------------------------------------------- |
| **State Rollback Mechanism** | Language-tracked incremental deltas + exponential flattening (`O(log H)`) | Explicit user-implemented `save_game_state` / `load_game_state` full snapshots | Host `memcpy` of entire 64 KB Wasm linear memory | Persistent immutable `Model` values with refcount COW structural sharing |
| **Determinism Enforcement** | Baked into custom language + built-in physics runtime | Developer responsibility (must avoid `HashMap`, non-deterministic floats, unseeded RNG) | Deterministic Wasm32 VM + fixed 60 Hz tick | Pure Roc functions have zero ambient I/O, clocks, or hidden globals by construction |
| **UI & Audio Rollback** | Built-in incremental UI updates + `25 ms` audio `slip` + sound matching | Manual (game author must suppress/dedupe audio and re-render UI) | Framebuffer + 4-channel synth state inside 64 KB RAM | Host-managed render list + declarative sound intent IDs with `slip` deduplication |
| **Ecosystem / Portability** | Hosted proprietary/closed platform (`easel.games`, browser-first) | Open-source Rust crate (native, Android, Wasm/WebRTC) | Open-source MIT/ISC multi-host runtime (web, native, handhelds) | Open-source Roc + Rust/Zig host (`id`, desktop, Wasm PWA, Android) |
| **Large-World Scaling** | High (incremental deltas avoid full-world copies) | Medium (full snapshot copy cost grows linearly with world size) | Hard-capped at 64 KB total RAM | High for tree/list `Model` via structural sharing; bounded by deep-copy hotspots |

## 5. Cross-Platform, Browser & Android Implications

- **Browser Tab Throttling & Mobile Backgrounding**: Easel's suspended-stopwatch fix directly targets Chrome/Safari/Firefox background tab throttling and mobile app-switching—the #1 source of WebRTC/WebTransport rollback desyncs in browser-delivered arcade catalogs.
- **Mobile Memory Envelopes**: Preemptive server-side rescheduling plus logarithmic snapshot compaction directly address Android/iOS WebView memory ceilings where keeping 30–60 full-world snapshots can trigger OS tab eviction.
- **No `16 MB` Asset Ceiling**: Removing the `16 MB` project size limit (bounded now only by account storage) shows the tension between tiny fantasy-console cartridges (`WASM-4` 64 KB, `Picotron` 256 KB PNG) and richer 2D tilemap/audio indie games.

## 6. Concrete Relevance & Actionable Ideas for ROC Arcade (`#28437`)

1. **Adopt Declarative Audio-Intent IDs + `25 ms` `slip` in the ROC Arcade Audio Host**: Because Roc cartridges emit pure audio commands per tick (e.g., `PlaySfx { id: SoundKey, tick: U64 }`), our Rust/SDL3/WebAudio host can deduplicate sounds across rollbacks by `(SoundKey, origin_tick)` and apply a `25 ms` `slip` window so late-discovered sounds play cleanly from sample 0 instead of clipping.
2. **Exploit Roc's Structural Sharing + Exponential History Pruning**: Instead of serializing `Model` to bytes on every tick for `GGRS`, a Roc Arcade host running pure Roc cartridges can retain references to immutable `Model` roots in memory (getting copy-on-write incremental rollback almost for free) and prune older roots using Easel's exponential spacing (`1, 2, 4, 8, 16, 32, 64` ticks) for deep replay/rewind scrubbing!
3. **Mandate Suspended-Stopwatch Detection & `200 ms` Rollback Cap in the Netplay Spec**: Update our `doc/roc-arcade-program/` netplay contract to require (a) monotonic-clock gap detection (`visibilitychange` / OS sleep) with graceful resync, (b) a configurable `max_rollback_ms` ceiling (default `200 ms`) and `50 ms` default input delay, and (c) strict separation of host network queues from cartridge `Model` state so rollback can never cause a `Hearing`-style queue leak.
4. **Separate Transient `PlayerConfig` from Shareable Deep-Link State**: For `id`/ROC Arcade web lobbies, keep cosmetic/local preferences out of matchmaking keys while encoding shareable game/seed/party links in a compact URL-safe format.

## 7. Primary Sources & Further Reading

- [Easel — 100% Incremental Rollback Netcode (December 1, 2026 update)](https://easel.games/blog/2026-dec-update)
- [Defold Foundation — Defold Release `1.14.2` (December 10, 2026)](https://defold.com/2026/12/10/Defold-1-14-2/)
- [MAME Development Team — With Great Power Comes Basic Responsibility (December 16, 2026)](https://www.mamedev.org/)
