# mGBA Savestate-in-PNG & Lua/GDB Harness for ROC Arcade Cartridge Testing

- **Slug**: `mgba-savestate-in-png-and-lua-gdb-harness-for-roc-arcade-cartridge-testing-2026`
- **Revision**: `r2` (promoted from `r1` starter synthesis)
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`, `lane1-b046`)
- **Date**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

**mGBA** (`0.10.5`, MPL-2.0) demonstrates three battle-tested architectural patterns that map directly onto ROC Arcade (`#28437`) cartridge durability and deterministic CI: (1) **Savestate-in-PNG** containers using zlib-compressed custom ancillary PNG chunks (`gbAs` main state + `gbAx` tagged extra data) so every save is simultaneously a human-viewable screenshot and a bit-exact snapshot ([mGBA Forums — `endrift` Savestate Format Spec](https://forums.mgba.io/showthread.php?tid=5624)); (2) **event-driven Lua frame callbacks** (`callbacks:add("frame", ...)`) with in-memory state buffers (`emu.saveStateBuffer()`), memory-range hashing, and headless `xvfb-run` / MCP harnesses ([mGBA Lua API Guide](https://www.skillsdirectory.com/skills/codeatcode-mgba), [`struktured-labs/mgba-mcp`](https://github.com/struktured-labs/mgba-mcp)); and (3) a **zero-hard-dependency core** with an attachable **GDB remote stub** for low-level inspection ([Companion `r2`](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)). Adopting a `rocS`/`rocX` PNG chunk layout and a deterministic frame-callback test harness gives ROC Arcade visual saves in `id` and automated regression coverage across all 298 catalog cartridges.

## 2. Savestate-in-PNG Binary Format Mechanics

Per mGBA author Vicki Pfau (`endrift`), mGBA supports two on-disk savestate representations controlled by the screenshot-extra-data toggle ([mGBA Forums — `endrift` Savestate Format Spec](https://forums.mgba.io/showthread.php?tid=5624)):

| Mode                       | Container Layout                                                                                                                                           | Compression & Endianness                                                                                            | Trade-Off                                                                                   |
| :------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------ |
| PNG Savestate (default)    | Standard PNG framebuffer thumbnail + ancillary `gbAs` chunk (main fixed-size state) + zero or more `gbAx` chunks (extra data: metadata, `.sav` SRAM, etc.) | `zlib` default compression per custom chunk; all state integers strictly **little-endian** (even on big-endian Wii) | Self-describing, human-browsable thumbnail, compact; PNG re-encoders strip ancillary chunks |
| Raw Uncompressed Savestate | Fixed-size raw core state bytes followed by an `extdata` table of `(type, size, offset)` entries                                                           | Uncompressed, little-endian                                                                                         | Directly inspectable in hex editors; larger on disk, no visual preview                      |

### `gbAx` Extensible Chunk Framing

Inside PNG savestates, each extra-data record occupies its own `gbAx` ancillary PNG chunk containing:

1. **4-byte `tag`** (identifying the extdata type, e.g., SRAM, RTC, metadata, cheats)
2. **4-byte `uncompressed_length`** (allowing bounded pre-allocation before inflation)
3. **`zlib`-compressed payload**

Because the chunk names begin with a lowercase letter (`g`), PNG decoders treat them as **ancillary** and safely ignore them when rendering the thumbnail in browsers, OS file managers, or `id`.

### ROC Arcade Adaptation (`rocS` + `rocX`)

ROC Arcade cartridges can mirror this exact invariant using lowercase ancillary PNG chunks:

- **`rocS`**: `zstd`- or `zlib`-compressed canonical little-endian game-state snapshot + schema version + 32-byte BLAKE3 cartridge hash (preventing cross-cartridge or stale-version loads).
- **`rocX`**: Tagged extra-data chunks (`4B tag + 4B uncompressed_len + compressed payload`) for deterministic input replay logs, RNG seeds, and achievement/leaderboard proofs.
- **ROM/Asset Immutability Assertion (The _Golden Sun_ Lesson)**: mGBA `0.10.5` fixed a subtle bug where reloading a savestate corrupted a small region of read-only ROM memory ([Companion `r2`](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)). ROC Arcade CI must hash read-only cartridge asset/code segments before and after every `save -> mutate -> load` cycle and fail on any single-bit drift.

## 3. Event-Driven Scripting, Determinism & GDB Debugging Harness

### Why Callbacks Beat Blocking Loops

mGBA's built-in Lua scripting engine (since `0.10`) exposes top-level objects `emu`, `C`, `callbacks`, `console`, `util`, and `socket`, and enforces an **event-driven callback model** (`callbacks:add("frame", fn)`, plus `alarm`, `crashed`, `keysRead`, `reset`, `savedataUpdated`, `sleep`, `shutdown`, `start`, `stop`) ([mGBA Lua API Guide](https://www.skillsdirectory.com/skills/codeatcode-mgba)). Writing a blocking `while true do frameadvance() end` loop freezes the emulator GUI ([mGBA Scripting Reddit Thread](https://www.reddit.com/r/emulation/comments/v0lifd/mgba_scripting_support_now_available_in_dev_builds/)).

### Deterministic Parity & Replay Patterns

- **In-Memory Anchor Snapshots**: Call `buf = emu.saveStateBuffer()` once after booting to a known frame and reuse `emu.loadStateBuffer(buf)` across test branches—never re-run variable-length intro sequences to reach a test point ([mGBA Lua API Guide](https://www.skillsdirectory.com/skills/codeatcode-mgba)).
- **Explicit State Bitmasking**: `emu.saveStateSlot(slot, flags)` uses explicit bitmasks (`SCREENSHOT=1`, `SAVEDATA=2`, `CHEATS=4`, `RTC=8`, `METADATA=16`, `ALL=31`) so automated tests can omit screenshot encoding when running thousands of fast rollbacks.
- **Input Hygiene**: Always clear synthetic key state (`emu.clearKeys` / `emu.setKeys(0)`) inside the frame callback—stale held keys are the #1 determinism test bug.
- **Memory-Range Hashing**: Hash target state regions (`emu.readRange(addr, len)`) in-process instead of dumping megabytes of RAM into logs, comparing hashes against golden runs.
- **Headless CI & MCP Automation**: Community harnesses such as [`struktured-labs/mgba-mcp`](https://github.com/struktured-labs/mgba-mcp) wrap `mgba-qt` under `xvfb-run` on Linux to run N frames, execute Lua scripts, dump OAM/WRAM, and emit golden PNG screenshots; ROC Arcade's pure-Roc headless runner can expose the same JSON-RPC/MCP verbs natively with zero Xvfb dependency.

## 4. Failure Modes & Operational Trade-Offs

1. **Social/CDN PNG Re-Encoding Destroys Ancillary Chunks**: Uploading a PNG savestate to chat apps, image proxies, or CDNs that re-compress or strip metadata silently deletes `gbAs`/`gbAx` (`rocS`/`rocX`) chunks. In `id`, PNG savestates must be stored as immutable raw blobs (content-addressed) and never passed through lossy thumbnail transcoders.
2. **Zip-Bomb / Decompression DoS**: Because `gbAx` carries an untrusted 4-byte `uncompressed_length`, decoders must enforce strict per-chunk and total-state memory caps before inflating untrusted user saves.
3. **Blocking Sockets on the Emulation Thread**: Calling blocking TCP `socket:connect()` inside an mGBA Lua callback stalls frame execution; ROC Arcade's external debug/MCP bridge must poll non-blocking queues at tick boundaries.
4. **CLI Flag Drift Across Versions**: Headless scripting CLI flags vary across mGBA builds; ROC Arcade should freeze its headless test CLI contract in a versioned schema from day one.

## 5. Cross-Platform, Wasm & Android Implications

- **Zero-Dependency Core Split**: Following mGBA's core/frontend split, ROC Arcade's cartridge state serialization (`rocS`/`rocX`) must live inside pure Roc/Rust core code with zero GUI, SDL, or OS dependencies so the exact same PNG savestate loads identically on Linux, macOS, Windows, Android, and browser Wasm.
- **Browser & Android Sharing**: A single `.png` savestate works natively with the Android Share Sheet, browser drag-and-drop, and `id` document galleries—users see the exact paused frame before clicking "Resume."

## 6. Epistemic Classification

- **Verified Facts**:
  - mGBA PNG savestates embed zlib-compressed `gbAs` (main state) and `gbAx` (`4B tag + 4B uncompressed length + zlib payload`) ancillary chunks in little-endian byte order ([mGBA Forums — `endrift`](https://forums.mgba.io/showthread.php?tid=5624)).
  - mGBA `0.10.5` fixed a savestate-load ROM corruption bug affecting _Golden Sun_ and maintains a zero-hard-dependency core with optional Lua/GDB/libpng/SDL2 frontends ([Companion `r2`](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)).
  - mGBA Lua scripting uses event-driven `callbacks:add("frame", ...)` hooks, `saveStateBuffer`/`loadStateBuffer`, bitmask save flags (`1..31`), and `readRange` memory access ([mGBA Lua API Guide](https://www.skillsdirectory.com/skills/codeatcode-mgba)).
- **Community / Ecosystem Patterns**:
  - `struktured-labs/mgba-mcp` demonstrates headless `xvfb-run` + Lua script execution + frame/OAM inspection for AI-assisted game testing ([`struktured-labs/mgba-mcp`](https://github.com/struktured-labs/mgba-mcp)).
- **Speculation / Proposed Design**:
  - Adopting `rocS`/`rocX` ancillary PNG chunks with 32-byte BLAKE3 cartridge hashes and strict decompression caps will give ROC Arcade portable visual saves across `id` and all host shells without introducing PNG-parser security regressions.

## 7. Concrete Relevance to `developing-today/code`

- **Roc & ROC Arcade (`#28437`)**: Standardize on `rocS`/`rocX` PNG savestates and a native headless frame-callback harness (no Xvfb required) that runs `save -> mutate -> reload -> assert asset hash unchanged` across every catalog game in CI.
- **`id`**: Render `rocS` PNG savestates natively as visual cards in `id` workspaces while preserving raw byte integrity (no image re-encoding) so clicking a save card launches the cartridge at that exact frame.
- **Launchpad**: Expose golden-frame PNG diffing and replay-log verification directly in Launchpad's cartridge release pipeline.
- **Super & Fleet**: Fleet CI workers can run thousands of headless frame-stepped determinism checks per minute in parallel without GPU drivers or display servers, publishing failing savestate PNGs directly to `Super` artifacts for one-click replay.

## 8. Related Research

- Primary deep dive: [mGBA (`0.10.5` -> `0.11`, 2025–2026)](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)
- Companion determinism & ABI docs: [Mesen2 -> `MesenCE` (`2.1.0`–`2.2.1`)](./mesen2-to-mesence-210-to-221-2025-2026-community-fork-cycle-accurate-multi-system-debugger-and-gb-link-cable-2026.md) and [Libretro & RetroArch Core ABI](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)

## 9. Primary Citations

- [mGBA Forums — Official Savestate Format & PNG Chunk Specification (`endrift`, Sep 2023)](https://forums.mgba.io/showthread.php?tid=5624)
- [mGBA Official Site & `0.10.5` Release Announcement (Mar 8, 2025)](https://mgba.io/)
- [mGBA Lua Scripting API Guide (`callbacks`, `saveStateBuffer`, `readRange`)](https://www.skillsdirectory.com/skills/codeatcode-mgba)
- [`struktured-labs/mgba-mcp` — Headless `xvfb-run` + Lua MCP Test Harness](https://github.com/struktured-labs/mgba-mcp)
- [mGBA Scripting Callback Architecture Discussion](https://www.reddit.com/r/emulation/comments/v0lifd/mgba_scripting_support_now_available_in_dev_builds/)
