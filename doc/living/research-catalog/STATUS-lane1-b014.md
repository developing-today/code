# Research Library Status — Lane 1 Batch 014 (`games-and-engines`)

- **Series ID**: `research-library-lane1-b014-v1`
- **Date**: 2026-12-21
- **Tracking**: Refs #20785, #28437
- **Base Commit**: `17a742183f676759a5299c2b7bc281649526ceeb`

## Batch 014 Deliverables (7 Files, 100% File-Disjoint)

### Deep Research (`r2`)

1. `doc/living/research-catalog/software-tools/wasm4-tic80-fantasy-console-architectures.md` — WASM-4 64 KB linear-memory ABI (`PALETTE`, `DRAW_COLORS`, `FRAMEBUFFER`, `SYSTEM_FLAGS`, `NETPLAY`) vs. TIC-80 (`240×136`, 16-color, multi-language + Wasm, source-buildable PRO, libretro/WebGPU/Android targets) and Roc/Wasm arcade host mapping.
2. `doc/living/research-catalog/software-tools/libretro-api-retroarch-wasm-android-frontends.md` — MIT-licensed `libretro.h` C ABI vs. GPLv3 RetroArch, monotonic non-increasing `retro_serialize_size()` invariant for rewind/netplay, Single- vs. Two-Instance Run-Ahead latency reduction, and Wasm/Android frontend constraints.
3. `doc/living/research-catalog/protocols-standards/ggpo-ggrs-rollback-netcode-deterministic-arcade.md` — GGPO (MIT C++) vs. GGRS (request-driven Rust, `SyncTest`, Matchbox WebRTC/Wasm), determinism invariants, and pure-functional Roc state-transition alignment.

### Newly Queued Starter Drafts (`r1`)

4. `doc/living/research-catalog/protocols-standards/webrtc-datachannel-ggrs-matchbox-browser-netplay.md` — Unordered/unreliable WebRTC DataChannels, Durable Objects signaling, and TURN fallback for browser/mobile rollback netplay.
5. `doc/living/research-catalog/software-tools/chd-rvz-arcade-disc-compression-preservation.md` — MAME CHD v5 (`libchdr`, `CHDSharp`, parent/child chains) vs. RVZ lossless compression and HTTP Range streaming from R2.
6. `doc/living/research-catalog/software-tools/bevy-ecs-deterministic-fixed-timestep-wasm.md` — Bevy ECS `FixedUpdate` determinism, `bevy_ggrs` snapshotting, and Wasm32/WebGPU bundle-size benchmarks.

### Tracker

7. `doc/living/research-catalog/STATUS-lane1-b014.md` — This batch status tracker.

## Next Queue Candidates (Lane 1 Batch 015+)

- Promote `webrtc-datachannel-ggrs-matchbox-browser-netplay.md`, `chd-rvz-arcade-disc-compression-preservation.md`, and `bevy-ecs-deterministic-fixed-timestep-wasm.md` from `r1` → `r2`.
- Deep-dive PICO-8/Voxatron bytecode & cart constraints vs. open fantasy consoles, plus Godot 4 Web/Wasm threading (`SharedArrayBuffer`/COOP/COEP) & Android export pipeline.
