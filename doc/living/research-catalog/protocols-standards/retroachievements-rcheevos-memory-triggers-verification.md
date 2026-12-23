# RetroAchievements (`rcheevos`) Memory-Inspection Triggers, Hardcore Mode & Verification

- **Slug**: `retroachievements-rcheevos-memory-triggers-verification`
- **Category**: `protocols-standards`
- **Lane**: `lane-1` (`games-and-engines`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`, `#28437`
- **Related Items**:
  - [Embedding `rcheevos` in Wasm & Roc/Rust Arcade Hosts](../software-tools/rcheevos-wasm-host-integration.md)
  - [`id-run-v1` Deterministic Run Verification](./id-run-v1.md)
  - [`id-leaderboard-v1` Leaderboard Protocol](./id-leaderboard-v1.md)
  - [Deterministic Replay Overlays](../topics-concepts/deterministic-replay-overlays.md)
  - [CPS-1 / CPS-2 & Neo Geo MVS Arcade Hardware Architecture](../topics-concepts/retro-arcade-hardware-cps1-cps2-neogeo-mvs-architecture.md)

## 1. Executive Summary

**RetroAchievements** adds live achievements, leaderboards, and rich presence to classic console and arcade games without modifying game ROMs. Its core C library, **`rcheevos`**, evaluates compact, declarative **memory-inspection trigger scripts** against an emulator's live guest RAM every frame. By separating **game identification (`rhash`)**, **frame-by-frame condition evaluation (`rc_trigger` / `rc_runtime`)**, and **session/API orchestration (`rc_client`)**, `rcheevos` turns opaque binary games into observable state machines.

For `developing-today/code`, `rcheevos` provides a battle-tested DSL and client lifecycle blueprint for declarative achievement/challenge triggers in the **ROC Arcade Catalog (`#28437`)**, while also highlighting why **client-side Hardcore mode alone cannot replace server-side deterministic replay verification (`id-run-v1`)** for competitive leaderboards.

## 2. Architecture of `rcheevos`

Per the official [`RetroAchievements/rcheevos`](https://github.com/RetroAchievements/rcheevos) repository and [release notes](https://github.com/RetroAchievements/rcheevos/releases), the library is modularized into four layers:

1. **Game Identification (`rhash` / `rc_hash.h`)**: Computes deterministic, console-specific 32-character MD5 hashes over ROMs, disc images, or archives using `rc_hash_initialize_iterator` / `rc_hash_generate`, supporting custom file/CD reader callbacks for ZIP and CHD containers and conditional build exclusions (`RC_HASH_NO_DISC`, `RC_HASH_NO_ROM`, `RC_HASH_NO_ZIP`, `RC_HASH_NO_ENCRYPTED`).
2. **Trigger & Condition Engine (`rc_runtime` / `rc_trigger`)**: Parses declarative achievement/leaderboard definitions into flat arrays of conditions and `memref` records (refactored from linked lists in recent releases to improve cache locality and share `AddAddress`/`AddSource` pointer chains across triggers).
   - **Condition types**: Current memory (`Mem`), previous-frame value (`Delta`), last _different_ value (`Prior`), hit-count accumulators, pointer chasing (`AddAddress`), arithmetic combinators (`AddSource`/`SubSource`), `PauseIf`, `ResetIf`, and `AndNext`/`OrNext` chains.
3. **High-Level Session Client (`rc_client_t`)**: Manages login tokens, game hashing/loading, frame ticking, subset completion (`RC_CLIENT_EVENT_SUBSET_COMPLETED`), rich presence pings (suspended when paused), and retry/backdating of unlocks via host-supplied HTTP and UI callbacks.
4. **Protocol URL Builder (`rapi`)**: Pure URL/payload serializer (`rc_api_user.h`, `rc_api_runtime.h`, `rc_api_common.h`) that performs **zero network I/O itself**, letting hosts plug in native HTTP, `libcurl`, or browser `fetch`.

## 3. Hardcore Mode vs. Server-Side Deterministic Replay

RetroAchievements splits unlocks into **Softcore (Casual)** and **Hardcore** tiers. As documented in compliant emulator integrations (e.g., [5DO RetroAchievements Docs](https://github.com/purelogiccode/5DO/blob/master/docs/RetroAchievements.md) and [ChaotixRecompiled](https://github.com/YuutaTsubasa/ChaotixRecompiled)):

- **Hardcore Mode Restrictions**: While active, the host must block loading save states, rewind, slowdown, frame advance, cheats, and TAS/input-movie playback (saving states and fast-forward remain allowed; enabling Hardcore mid-session forces a machine reset).
- **Client Approval Gate**: RetroAchievements servers require explicit client approval (`User-Agent` / version allowlist) before Hardcore unlocks or leaderboard submissions count; unapproved clients receive a zero-point `Warning: Unknown Emulator` achievement and are downgraded to Casual.
- **Trust Boundary Comparison**:

| Property                  | RetroAchievements Hardcore (`rcheevos`)                                                 | `developing-today/code` (`id-run-v1` + `id-leaderboard-v1`)                  |
| ------------------------- | --------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| **Verification Locus**    | Client-side trust + allowlisted emulator binary                                         | Server/validator deterministic re-execution of input log                     |
| **ROM/Game Modification** | Zero ROM modification (external RAM peek)                                               | Explicit host-game ABI + deterministic state hash                            |
| **Offline Resilience**    | Durable pending-unlock queue (syncs on reconnect; leaderboards require live connection) | Fully offline input-log recording; async server verification on upload       |
| **Anti-Cheat Ceiling**    | Vulnerable to patched clients / memory editors; mitigated by manual moderation          | Cryptographically & deterministically verifiable against canonical game Wasm |

## 4. Failure Modes & Integration Gotchas

1. **Host Memory Swizzling & Endianness**: As tracked in [`rcheevos#302`](https://github.com/RetroAchievements/rcheevos/issues/302), emulators that byte-swap 16-bit or 32-bit guest RAM words for host performance (`address ^ 1` or `address ^ 3`) leak swapped layouts into `libretro` memory pointers, breaking `rc_client_peek_le` unless the emulator exposes an unswizzled peek callback.
2. **Save-State Hit-Count Drift**: In Casual mode, loading a save state after an achievement definition updates on the server invalidates serialized hit-count state; compliant clients key saved progress to the active definition version and reset hit counts on mismatch.
3. **Pause-Ping Drift & Session Timeouts**: Sending rich-presence heartbeat pings while an emulator is paused inflates playtime and can desync sessions; recent `rcheevos` releases suppress pings when no frames are processed.
4. **Static Recompilations**: Statically recompiled ports (e.g., `ChaotixRecompiled`) can reuse RetroAchievements sets in Casual mode if they expose an equivalent RAM layout, but are excluded from Hardcore mode because native binary behavior may diverge from cycle-accurate emulation.

## 5. Cross-Platform, Wasm & Android Implications

- **Zero-I/O C Core Fits Wasm**: Because `rcheevos` delegates all file reads and HTTP requests to host callbacks, it compiles cleanly to `wasm32` (Emscripten or `wasm32-unknown-unknown` via a thin C/Rust shim) and Android NDK with no OS socket dependencies.
- **Declarative Challenge DSL for Roc Arcade**: Instead of hardcoding every achievement in game logic, a small `rcheevos`-inspired declarative predicate engine over an exported Roc state struct lets **Launchpad** add seasonal challenges, daily leaderboards, and rich presence without recompiling game binaries.

## 6. Concrete Relevance to `developing-today/code`

- **Dual-Layer Verification**: Combine an `rcheevos`-style declarative trigger evaluator (for instant client-side toast popups, progress bars, and rich presence) with **`id-run-v1`** server-side deterministic replay re-execution (for authoritative **`id-leaderboard-v1`** rankings and Hardcore badges).
- **Canonical State Exposure**: Define a flat, little-endian, unswizzled `StateView` memory region in Roc Arcade hosts so both `rcheevos`-style triggers and replay-overlay debuggers inspect game state identically across x86_64, ARM64, and Wasm.
- **Offline Unlock Queue**: Adopt the checksummed atomic pending-unlock queue pattern for offline-first mobile/handheld play, syncing achievements and `id-run-v1` replay blobs when connectivity returns.

## 7. Primary Citations

- GitHub (`RetroAchievements`), [rcheevos Core Library & API Overview](https://github.com/RetroAchievements/rcheevos)
- GitHub (`RetroAchievements`), [rcheevos Releases — Array-Allocated Triggers, Subsets & Build Flags](https://github.com/RetroAchievements/rcheevos/releases)
- GitHub (`RetroAchievements`), [Issue #302 — Core Memory Swizzling & `rc_client_peek_le`](https://github.com/RetroAchievements/rcheevos/issues/302)
- GitHub (`purelogiccode/5DO`), [RetroAchievements Hardcore Compliance & Offline Queue Architecture](https://github.com/purelogiccode/5DO/blob/master/docs/RetroAchievements.md)
- GitHub (`YuutaTsubasa/ChaotixRecompiled`), [RetroAchievements Casual Integration in Static Recompilations](https://github.com/YuutaTsubasa/ChaotixRecompiled)
