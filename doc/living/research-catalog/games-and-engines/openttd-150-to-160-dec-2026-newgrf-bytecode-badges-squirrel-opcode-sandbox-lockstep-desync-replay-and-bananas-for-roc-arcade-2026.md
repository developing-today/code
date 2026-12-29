# OpenTTD 15.0 to 16.0 (Jan–Dec 2026): NewGRF Bytecode & Badges, Squirrel Opcode/Memory Sandboxing, Deterministic Lockstep Desync Replay, BaNaNaS, and GPL-2.0 Lessons for ROC Arcade

- **Category**: Games & Engines — Deterministic Simulation, Mod Bytecode, Sandboxed Scripting, Lockstep Replay, and Content Distribution
- **Status**: Living Research Reference (Verified December 2026)
- **Program Alignment**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`), `doc/roc-arcade-program/`
- **Primary Upstream**: [OpenTTD](https://www.openttd.org/) (`15.0` released 2026-01-01 through `16.0` released 2026-12-19 UTC; GPL-2.0-only)
- **Last Verified**: 2026-12-27

## 1. Executive Summary & Relevance to ROC Arcade (`#28437`)

OpenTTD is one of the longest-running production examples of a deterministic, multiplayer-safe simulation engine with two distinct user-extensibility layers—a declarative/bytecode asset-and-rule system (**NewGRF**) and a metered imperative scripting VM (**Squirrel** for AIs and GameScripts)—paired with a content-addressed mod registry (**BaNaNaS**) and a battle-tested lockstep desync-bisection pipeline. Across calendar year 2026, OpenTTD shipped two major releases—**`15.0`** (2026-01-01, followed by `15.1`–`15.3`) and **`16.0`** (2026-12-19 12:22 UTC)—that directly illuminate architectural decisions for the ROC Arcade runtime:

1. **Dual-tier extensibility separates safe data/state machines from metered imperative logic**: NewGRF provides compact, deterministic decision trees (`VarAction2`, callbacks, and `15.0` Badges) with zero host I/O, while Squirrel AIs and GameScripts run inside a 64-bit deterministic VM enforced by per-tick opcode budgets (`SQOpsLimiter`), suspendable list operations (`16.0`), and full container memory accounting (`16.0`).
2. **Desync debugging must be designed into the engine from day one**: OpenTTD's `-d desync=1..3` instrumentation (command logging, per-tick vehicle/YAPF cache verification, and periodic deterministic savegame checkpoints) plus `DEBUG_DUMP_COMMANDS` replay lets maintainers isolate whether a divergence stems from savegame incompleteness, stale caches, undefined behavior, or unstable sort comparators (`#16100`).
3. **Multiplayer mod resolution requires cryptographic pinning**: BaNaNaS pins every NewGRF, AI, GameScript, and BaseSet in a savegame or multiplayer handshake by identifier plus MD5 hash, enabling automatic client synchronization without manual mod-pack assembly.
4. **Community-owned mobile ports carry acute bus-factor risk**: While upstream maintains an Emscripten WebAssembly target, the widely used unofficial Android port (`org.openttd.sdl`, `1M+` Play Store downloads) froze at `14.1.rev130` (May 15, 2025) after its solo maintainer was conscripted into the Ukrainian military—reinforcing why ROC Arcade must own its first-party Android and Wasm host builds directly.
5. **Strict GPL-2.0-only boundary**: OpenTTD is licensed under **GPL-2.0-only**; ROC Arcade can study its architecture, protocols, and debugging methodologies, but must never copy source code or GPL-covered data structures into permissive or dual-licensed ROC Arcade runtimes.

## 2. 2026 Release Timeline: `15.0` through `16.0`

Primary source: [OpenTTD `changelog.md`](https://github.com/OpenTTD/OpenTTD/blob/master/changelog.md), [OpenTTD Downloads](https://www.openttd.org/downloads/openttd-releases/latest), and [OpenTTD 15.0-beta3 News](https://www.openttd.org/news/2025/08/31/openttd-15-0-beta3).

| Release                   | Date (UTC)               | Key Architectural & Platform Milestones                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| :------------------------ | :----------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`15.0`**                | 2026-01-01               | Encrypted client/server/admin connections (`#12300`, `#11878`), passwordless auth (`#12323`), client allow-lists replacing company passwords (`#12337`, `#12326`), SDL1.2 dropped (`#13298`), UCS2/UTF-16 scripts dropped (`#13992`), NewGRF Badges (`#13073`, `#13993`), bridges over stations/roadstops/locks/docks (`#14477`, `#14594`, `#14595`), house type limit `512 -> 4096` (`#12288`), Ogg Opus SFX (`#13055`), Squirrel `SQOpsLimiter` & memory-limit hardening (`#14322`, `#14568`).       |
| **`15.1`**                | 2026-01-24               | Post-release stabilization, NewGRF badge index overflow fix (`#14933`), Squirrel iteration/memory fixes (`#14805`), savegame vs. newgame time-setting desync fix (`#14904`).                                                                                                                                                                                                                                                                                                                           |
| **`15.2`**                | 2026-02-18               | Squirrel array/string slice bounds & sort mutation checks (`#15106`), UI and network stability fixes.                                                                                                                                                                                                                                                                                                                                                                                                  |
| **`15.3`**                | 2026-04-04               | Final `15.x` maintenance release; fixed multiplayer desync triggered during train crashes (`#15338`).                                                                                                                                                                                                                                                                                                                                                                                                  |
| **`16.0-beta1`..`beta5`** | 2026-06-25 to 2026-10-24 | Max vehicles per type raised to `10,000` (`#15810`), LibSoxr audio resampling (`#15924`), bridges over depots (`#15836`), double-ended ships (`#16002`), realistic backward train reversing (`#15379`, `#15391`), screensaver mode (`#15350`), Squirrel container memory accounting (`#14954`) and suspendable `ScriptList` methods (`#14943`, `#14762`), terraforming (`#16021`) and moving station sign (`#16098`) desync fixes, unstable sort comparator fix in `GenerateCompanyColour` (`#16100`). |
| **`16.0-RC1`..`RC3`**     | 2026-10-31 to 2026-12-08 | Windows Direct3D 11 video driver (`RC2`/`RC3`), backward-driving train animation fixes (`RC2`), OpenTTD TTF fonts `v0.9.2`, Atari TTD re-release auto-detection (`#15483`).                                                                                                                                                                                                                                                                                                                            |
| **`16.0`**                | 2026-12-19               | Stable `16.0` release (12:22 UTC) consolidating D3D11, LibSoxr, `10,000`-vehicle cap, NewGRF unlimited per-GRF industry tiles (`#12183`), `0xFF` ID-hole removal (`#15956`), custom waypoint layouts (`#15616`), and hardened Squirrel VM accounting.                                                                                                                                                                                                                                                  |

### 2.1 Security & Network Modernization in `15.0`

OpenTTD `15.0` retired legacy plaintext multiplayer patterns that are common traps in indie/retro engines:

- **Encrypted transport by default**: Client-server and admin port connections now support encryption (`#12300`, `#11878`), and insecure admin logins are disabled by default (`#11878`).
- **Passwordless authentication & allow-lists**: Replaced shared company passwords—historically vulnerable to replay and brute force—with passwordless public-key authentication (`#12323`) and explicit client allow-lists (`#12337`, `#12326`).
- **Legacy surface pruning**: Dropping SDL1.2 (`#13298`) and UCS2/UTF-16 script encodings (`#13992`) reduced platform-specific divergence and UTF-8/UTF-16 string-indexing edge cases across multiplayer peers.

## 3. NewGRF Extensibility: Bytecode Decision Trees, Badges & Limit Expansion

NewGRF (authored in NML or raw NFO bytecode) is OpenTTD's deterministic asset and gameplay-rule format. Unlike general-purpose scripting, NewGRF runs pure, bounded, stateless queries (`VarAction2` chains and callbacks) against engine-exposed variables and sprite tables—making it inherently safe against infinite loops, host I/O leaks, and nondeterministic timers.

### 3.1 `15.0`–`16.0` NewGRF Capabilities

- **NewGRF Badges (`15.0`, `#13073`, `#13993`, `#14933`)**: Introduced a structured, tag-based metadata/taxonomy system (badges with labels, classes, and icons) so independent NewGRF packs can categorize vehicles, stations, objects, and rail/road types without colliding on brittle numeric IDs or string hacks.
- **Expanded numeric & layout budgets**:
  - House type limit expanded from `512` to `4096` (`#12288`).
  - Fixed rail station layouts expanded up to `256` tiles (`#12554`).
  - Textstack expanded to `16` registers (`#14224`) for complex localized string formatting.
  - Multiple track types per train engine (`#14357`) and `VarAction2` special sentinel values `0x7FFE`/`0x7FFF` (`#14149`).
  - `16.0` removed the per-GRF industry tile limit (`#12183`), eliminated legacy `0xFF` ID holes across airport tiles, objects, and industry tiles (`#15956`), added custom waypoint layouts via callback 24 (`#15616`), and exposed town production/transport cargo variables (`#15195`, `#15198`, `#15200`).
- **Modern audio assets**: Ogg Opus sound effect support (`#13055`) in `15.0` paired with LibSoxr high-quality audio resampling (`#15924`) in `16.0` cuts content-pack bandwidth without sacrificing sample-rate fidelity.

### 3.2 Design Lesson for ROC Arcade Cartridges

ROC Arcade's Roc-compiled pure game logic already shares NewGRF's strongest property—**pure, effect-free evaluation separated from host capabilities**. However, NewGRF's evolution from fixed 8-bit ID tables (and `0xFF` sentinel holes) toward **Badges** (`15.0`) and **hole-free 16-bit IDs** (`16.0`) is a cautionary tale: any ROC Arcade cartridge metadata schema (tilesets, entity tags, input bindings, audio banks) should use namespaced string/symbol tags and 32-bit opaque handles from v1 rather than compact 8-bit indices with reserved sentinel values.

## 4. Squirrel AI & GameScript VM: Hardening Metered Sandboxes

OpenTTD embeds a customized **Squirrel** VM to run untrusted community AIs and GameScripts inside the deterministic simulation loop. Primary sources: [OpenTTD `AIController` API](https://docs.openttd.org/ai-api/classAIController), [OpenTTD Script Wiki](https://wiki.openttd.org/en/Development/Script/Need%20To%20Know), and [OpenTTD `changelog.md`](https://github.com/OpenTTD/OpenTTD/blob/master/changelog.md).

### 4.1 Core Determinism & Isolation Guarantees

1. **Fixed 64-bit integer semantics across architectures**: OpenTTD compiles Squirrel with 64-bit integers on both 32-bit and 64-bit hosts so arithmetic overflow and bit shifts never diverge across peers.
2. **Per-tick opcode budgeting & cooperative preemption**: Each script receives a fixed opcode slice per game tick (`AIController.GetOpsTillSuspend()`). Exhausting the budget suspends the Squirrel coroutine until the next tick, preventing a single script from stalling the simulation frame. Commands sent by scripts can also be rate-limited via `SetCommandDelay()`.
3. **Hard memory ceilings**: Exceeding the configured script allocation limit terminates the offending script cleanly rather than OOM-crashing the host server.
4. **Lexer/encoding determinism quirk**: Community scripts (e.g., [CIRS-Growth](https://github.com/Maicarons/CIRS-Growth)) must save `settings_text.nut` with a UTF-8 BOM because Squirrel's lexer treats BOM-less files under legacy encoding assumptions—an instructive reminder to enforce strict, BOM-free UTF-8 at the parser boundary in ROC Arcade.

### 4.2 Critical `15.0`–`16.0` Sandbox Hardening Fixes

The 2025–2026 bug fixes in OpenTTD's Squirrel integration expose the exact failure modes any metered scripting/Wasm sandbox hits in production:

- **Native helper bypass of opcode metering (`#14322`)**: `SQOpsLimiter` previously had no effect inside native valuator/filter callbacks on `ScriptList`, letting a script trigger unbounded C++ work inside a single VM opcode. `16.0` went further by making `ScriptList` methods explicitly **suspendable** (`#14943`, `#14762`) so large list evaluations yield cleanly when the tick's opcode budget runs out.
- **Unaccounted container heap allocations (`#14568`, `#14954`)**: Prior to `16.0`, C++-backed `Array`, `PriorityQueue`, and `ScriptList` contents bypassed the Squirrel VM's allocation tracker, allowing runaway memory growth or allocation-limit crashes. `16.0` (`#14954`) folds container backing storage directly into the script's memory cap.
- **Iterator invalidation & slice bounds (`#14805`, `#15106`)**: Mutating a list during `SwapList` iteration (`#14805`) or passing out-of-bounds array/string slice indices / mutating during sort (`#15106`) caused undefined behavior across C++/VM boundaries.

**ROC Arcade Takeaway**: When ROC Arcade hosts untrusted community cartridges or AI bots (whether via Wasm fuel metering or a Roc host capability layer), **host-function calls must charge fuel proportional to work performed** (or yield cooperatively) and **host-allocated collections must count against the guest's memory quota**. Metering only guest bytecode instructions leaves a wide DoS and frame-stall loophole.

## 5. Deterministic Lockstep & Desync Bisection Architecture

OpenTTD uses a deterministic lockstep model where only player commands (DoCommands) travel over the network and every client advances the simulation identically. Primary sources: [OpenTTD `docs/debugging_desyncs.md`](https://github.com/OpenTTD/OpenTTD/blob/master/docs/debugging_desyncs.md) and [OpenTTD `docs/desync.md`](https://github.com/OpenTTD/OpenTTD/blob/master/docs/desync.md).

### 5.1 Four-Tier `-d desync` Instrumentation

OpenTTD ships built-in desync diagnostics toggled at runtime without recompiling the core simulation:

| Level | Flag          | What It Records / Validates                                                                                                     | Primary Diagnostic Use                                                                                         |
| :---- | :------------ | :------------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------- |
| **0** | `-d desync=0` | Default production mode (minimal overhead).                                                                                     | Normal play and final replay verification.                                                                     |
| **1** | `-d desync=1` | Dumps every executed network command to `commands-out.log` plus periodic state hashes.                                          | Capturing a minimal command trace to reproduce a reported multiplayer desync.                                  |
| **2** | `-d desync=2` | Level 1 **plus** per-tick recomputation and comparison of vehicle caches and YAPF pathfinder caches against live cached values. | Catching stale-cache invalidation bugs immediately on the tick they occur rather than hundreds of ticks later. |
| **3** | `-d desync=3` | Level 2 **plus** periodic deterministic savegames (`dmp_cmds_XXXXXXXX_YYYYYYYY.sav`) written at defined network ticks.          | Binary-search bisection of long multiplayer sessions.                                                          |

### 5.2 Deterministic Replay & Bisection Workflow

With `DEBUG_DUMP_COMMANDS` enabled, a maintainer replays a captured `commands.log` headlessly:

```bash
openttd -D -d desync=0 -g startsavegame.sav
```

By replaying from progressively later `dmp_cmds_XXXXXXXX_YYYYYYYY.sav` checkpoints, engineers classify every desync into one of four root-cause buckets:

1. **Savegame incompleteness**: A state field was omitted from serialization/deserialization, so a joining client (or reloaded checkpoint) diverges immediately from the server (e.g., `15.1` `#14904` newgame vs. savegame time settings).
2. **Stale derived cache**: Vehicle acceleration, cargo, or YAPF pathfinder caches were not invalidated on state mutation (caught directly by `-d desync=2`).
3. **Test-run (`DC_EXEC` unset) mutation**: OpenTTD executes commands twice—first in dry-run/cost-estimation mode, then in commit mode. Mutating global or RNG state during the test run causes client-only divergence (e.g., `16.0-beta4` terraforming `#16021` and `16.0-beta5` moving station sign `#16098`).
4. **Cross-platform UB or unstable sort**: Comparing pointers, relying on unspecified `std::sort` tie-breaking (fixed in `16.0` `#16100` `GenerateCompanyColour`), or floating-point rounding differences across CPUs/compilers.

**ROC Arcade Takeaway**: ROC Arcade's deterministic simulation harness should adopt OpenTTD's three-tier diagnostic ladder (`log commands` -> `validate derived caches every tick` -> `checkpoint snapshots for replay bisection`) alongside GGRS-style state checksums. Because Roc enforces pure functions and immutable values at the language level, category (3) test-run mutations and category (2) hidden mutable caches are dramatically easier to prevent structurally—leaving serialization completeness and explicit deterministic tie-breaking in sorts as the primary invariants to fuzz-test in CI.

## 6. BaNaNaS Online Content Pipeline & Multiplayer Sync

**BaNaNaS** (`bananas.openttd.org`) is OpenTTD's official online content repository ([OpenMods OpenTTD Guide](https://openmods.net/guides/getting-started-openttd)). Its architecture solves a problem ROC Arcade will face directly once community cartridges and asset packs scale:

- **Content-addressed multiplayer manifest**: Every server advertises the exact list of active NewGRFs, AIs, GameScripts, and BaseSets keyed by unique ID (`GRFID`) and cryptographic digest (MD5 in OpenTTD's legacy format; ROC Arcade should use **BLAKE3**).
- **One-click client sync**: Joining clients automatically query BaNaNaS over HTTPS for missing packages matching the exact server hash, resolve transitive dependencies (e.g., a NewGRF requiring a specific base set or library), and mount them before downloading the map snapshot.
- **Savegame reproducibility**: Because the content manifest is embedded in every `.sav` header, a savegame from years earlier can still fetch the exact historical revision of each NewGRF rather than silently breaking on a newer incompatible version.

## 7. Emscripten WebAssembly vs. Unofficial Android Port (`org.openttd.sdl`)

OpenTTD's 2025–2026 platform story highlights a critical operational lesson for ROC Arcade's desktop + Android + Web targets:

- **First-party Emscripten (Wasm) target**: Upstream OpenTTD maintains Emscripten build infrastructure (`#8355`, `#11109` bootstrapping, `#9248` WebSocket Secure / WSS multiplayer over HTTPS), keeping web builds aligned with upstream C++ and SDL2/3 changes.
- **Unofficial Android port bus-factor failure**: The primary Android distribution on Google Play ([`org.openttd.sdl`](https://play.google.com/store/apps/details?id=org.openttd.sdl), `1M+` downloads, also archived on [APKMirror `pelya/openttd`](https://www.apkmirror.com/apk/pelya/openttd/)) was maintained outside upstream by solo developer Sergii Pylypenko (`pelya`). Releases froze at **`14.1.rev130` (May 15, 2025, ~41.5–65 MB APK)** after the maintainer was conscripted into the Ukrainian military—meaning Android users have been stranded two major versions behind (`15.0` and `16.0`) with incompatible multiplayer protocol versions.
- **Desktop rendering modernization**: Meanwhile, upstream `16.0` added a native **Windows Direct3D 11** video driver (`16.0-RC2`/`RC3`) alongside OpenGL and software blitters, showing that even 2D isometric engines benefit from modern GPU presentation paths to avoid OS compositor stalls and high-DPI scaling artifacts.

## 8. Synthesis Matrix: OpenTTD Patterns Mapped to ROC Arcade (`#28437`)

| Architectural Dimension   | OpenTTD `15.0`–`16.0` Practice                                                                          | Gap / Risk Observed                                                                        | Recommended ROC Arcade (`#28437`) Adoption                                                                                                             |
| :------------------------ | :------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Mod / Extension Split** | NewGRF bytecode/Badges (pure queries) + Squirrel VM (metered imperative scripts).                       | Native helpers (`ScriptList`) initially bypassed opcode & memory caps until `15.0`/`16.0`. | Pure Roc game logic as default cartridge layer; if imperative scripting/Wasm plugins are added, meter host calls and count host-side container memory. |
| **Taxonomy & IDs**        | Migrated from 8-bit IDs with `0xFF` holes to Badges (`15.0`) and hole-free IDs (`16.0`).                | Legacy 8-bit ceilings required repeated limit bumps (`512 -> 4096`, `10,000` vehicles).    | Use namespaced string tags + 32-bit opaque handles in cartridge schemas from day one.                                                                  |
| **Determinism & Desyncs** | `-d desync=1..3` (command log, per-tick cache validation, periodic save checkpoints) + headless replay. | Unstable sorts (`#16100`), dry-run mutations (`#16021`), savegame omissions (`#14904`).    | Embed deterministic command-log + checkpoint-replay fuzzing and stable-sort linting into ROC Arcade CI.                                                |
| **Content Distribution**  | BaNaNaS content-addressed catalog (GRFID + MD5) with auto-sync on multiplayer join.                     | MD5 is collision-weak for modern adversarial threat models.                                | Use BLAKE3-pinned cartridge & asset-pack manifests for multiplayer sync and replay preservation.                                                       |
| **Network Auth**          | `15.0` encrypted connections, passwordless public-key auth, client allow-lists.                         | Legacy plaintext/shared passwords had to be deprecated later.                              | Require authenticated, encrypted transport (e.g., QUIC/Iroh or TLS/WSS) and public-key identity from v1.                                               |
| **Mobile & Web Reach**    | Upstream Emscripten Wasm; unofficial Android port stuck at `14.1.rev130` (May 2025).                    | Community-maintained Android wrapper suffered single-maintainer stall.                     | Keep Android (NDK/SDL3/Vulkan-GLES) and Wasm hosts in the primary first-party CI pipeline.                                                             |
| **Licensing**             | Strictly **GPL-2.0-only**.                                                                              | Copyleft incompatibility with permissive/commercial app-store or dual-licensed runtimes.   | Clean-room study only—never copy OpenTTD code, NewGRF bytecode tables, or GPL assets.                                                                  |

## 9. Related Research Catalog Entries

- [OpenRCT2 `v0.5.0` to `v0.5.8` (Dec 2026): QuickJS-ng No-JIT Plugin Sandbox, Lockstep Desyncs, Android & OpenTTD 15](./openrct2-v050-to-v058-dec-2026-quickjs-ng-no-jit-plugin-sandbox-lockstep-desyncs-android-and-openttd-15-for-roc-arcade-2026.md)
- [OpenRA 2026 Playtests: .NET 10 ARM64, Fixed-Point Lockstep, MiniYAML Traits, Replays & GPLv3 Boundary](./openra-2026-playtests-dotnet10-arm64-fixed-point-lockstep-miniyaml-traits-replays-and-gplv3-boundary-for-roc-arcade-2026.md)
- [Luanti `5.10` to `5.18.1` (2024–2026): Voxel Platform, Mod Sandbox, SSCSM, Luma/Flint & Wasm OPFS](./luanti-510-to-5181-2024-2026-voxel-platform-mod-sandbox-sscsm-luma-flint-and-wasm-opfs-for-roc-arcade-2026.md)
- [ScummVM 2026 CalVer (`2026.1`–`2026.4`): MetaEngine, OSystem, Event Recorder & Multi-Engine Preservation](./scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)
- [Picotron `0.2` to `0.3` Beta (2026): Fantasy Workstation, POD Filesystem, PFX6416 Synth, 8 MIPS Lua 5.4 & 256K PNG Cartridges](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)
- [GGRS & Wasm Deterministic Rollback Netcode (2025–2026): Safe Rust GGPO, State Checksums & Byte-Diff Desync Debugging](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)
- [WASM-4: 64KB WebAssembly Fantasy Console, MMIO, Save States & GGPO Netplay](./wasm4-64kb-webassembly-fantasy-console-mmio-save-states-and-ggpo-netplay-2026.md)

## 10. Primary Sources

1. [OpenTTD Official Website](https://www.openttd.org/)
2. [OpenTTD Latest Releases & Downloads (`16.0`, Dec 19, 2026)](https://www.openttd.org/downloads/openttd-releases/latest)
3. [OpenTTD `changelog.md` (`15.0`–`16.0`, master branch)](https://github.com/OpenTTD/OpenTTD/blob/master/changelog.md)
4. [OpenTTD `15.0-beta3` Release Notes](https://www.openttd.org/news/2025/08/31/openttd-15-0-beta3)
5. [OpenTTD `docs/debugging_desyncs.md`](https://github.com/OpenTTD/OpenTTD/blob/master/docs/debugging_desyncs.md)
6. [OpenTTD `docs/desync.md`](https://github.com/OpenTTD/OpenTTD/blob/master/docs/desync.md)
7. [OpenTTD `AIController` Squirrel API Reference](https://docs.openttd.org/ai-api/classAIController)
8. [OpenTTD Script Development Wiki — Need To Know](https://wiki.openttd.org/en/Development/Script/Need%20To%20Know)
9. [OpenMods — Getting Started with OpenTTD & BaNaNaS](https://openmods.net/guides/getting-started-openttd)
10. [CIRS-Growth GameScript README (UTF-8 BOM Squirrel Lexer Note)](https://github.com/Maicarons/CIRS-Growth)
11. [Google Play — OpenTTD Android (`org.openttd.sdl`)](https://play.google.com/store/apps/details?id=org.openttd.sdl)
12. [APKMirror — `pelya/openttd` (`14.1.rev130`, May 15, 2025)](https://www.apkmirror.com/apk/pelya/openttd/)
