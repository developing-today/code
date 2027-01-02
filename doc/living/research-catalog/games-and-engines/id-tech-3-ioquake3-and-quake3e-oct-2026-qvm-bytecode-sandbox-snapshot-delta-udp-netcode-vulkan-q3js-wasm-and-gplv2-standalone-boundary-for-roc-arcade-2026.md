# id Tech 3 (`ioquake3`, `Quake3e` Oct 2026, and `q3js` WASM): QVM Bytecode Sandbox, Snapshot-Delta UDP Netcode, Vulkan Renderer, and GPLv2 Standalone Boundary for ROC Arcade

- **Research lane:** Lane 1 — Games & Engines (`developing-today/code`, `Refs #20785`, `Refs #28437`)
- **Snapshot date:** 2027-01-02 (covering releases and forks through October 2026)
- **Primary repositories:** [ioquake/ioq3](https://github.com/ioquake/ioq3), [ec-/Quake3e](https://github.com/ec-/quake3e), [jnz/q3vm](https://github.com/jnz/q3vm), [lklacar/q3js](https://github.com/lklacar/q3js), [eser/q3now](https://github.com/eser/q3now)
- **License & content boundary:** Engine source is **GPLv2** (originally released by id Software); commercial Quake III Arena `.pk3` assets remain proprietary, while `com_standalone 1` and free-content projects such as [OpenArena](https://packagehub.suse.com/packages/openarena-data/) (`GPL-2.0+` data) enable fully free standalone games ([ioquake/ioq3](https://github.com/ioquake/ioq3)).

## 1. Executive Summary

**id Tech 3** (Quake III Arena, 1999) and its active 2025–2026 open-source continuations—**`ioquake3`** (canonical portable reference base with CMake, SDL2, OpenGL2/GLES, and Emscripten WASM), **`Quake3e`** (performance- and security-hardened Vulkan/OpenGL engine updated **October 14, 2026**), and **`q3js`** (Emscripten WebAssembly browser runtime + WebSocket-to-UDP gateway)—matter deeply to the **ROC Arcade Catalog (`#28437`)** for two architectural reasons that predate modern WebAssembly by two decades:

1. **The Quake Virtual Machine (QVM) host-guest sandbox:** id Tech 3 treats the engine as a micro-OS exposing integer-numbered system calls to three isolated guest VMs (`game`, `cgame`, `q3_ui`) compiled from C via LCC + `q3asm` into portable 32-bit stack-machine bytecode (interpreted, JIT-compiled, or swapped for native shared libraries) ([Fabien Sanglard, QVM Review](https://fabiensanglard.net/quake3/qvm.php)). This is the direct historical ancestor of WASM-4, `wasmcart`, and Roc's platform/host ABI split.
2. **Snapshot-delta UDP networking with C struct introspection:** Rather than relying on TCP or bespoke per-RPC serialization, id Tech 3 keeps a 32-slot circular history of full world snapshots per client and diffs against the last acknowledged snapshot via `netField_t` offset tables, bit-masked fields, and pre-computed Huffman compression ([Fabien Sanglard, Network Model](https://fabiensanglard.net/quake3/network.php)).

## 2. Architecture: QVM Bytecode Sandbox & Micro-OS Host Boundary

As documented in [Fabien Sanglard's id Tech 3 architecture review](https://fabiensanglard.net/quake3/index.php) and [QVM internals analysis](https://fabiensanglard.net/quake3/qvm.php), roughly **30% of the id Tech 3 codebase** is dedicated to the VM runtime and its bundled ANSI C toolchain (`LCC` + `q3asm`):

- **Three isolated guest modules:** The server runs `game.qvm` (authoritative rules and bot AI via `bot.lib`), while the client runs `cgame.qvm` (entity culling, client-side prediction, rendering submission via `CG_R_RENDERSCENE`) and `q3_ui.qvm` (menus).
- **Single entry / single exit ABI:** Host-to-guest dispatch always enters `vmMain` (placed at fixed text offset `0x2D` by `q3asm`) via `VM_Call(vm, callnum, ...)` with up to 11–12 32-bit arguments. Guest-to-host calls emit `CALLI4` with a **negative integer symbol index**, trapping into a single host `systemCall(int *parms)` dispatcher.
- **Zero dynamic linking & bounded memory:** QVM modules cannot dynamically link host libraries—even `strlen` and `memset` cross the syscall boundary—and run inside bounded static linear memory with no garbage collector ([Fabien Sanglard, QVM Review](https://fabiensanglard.net/quake3/qvm.php), [jnz/q3vm](https://github.com/jnz/q3vm)).
- **Three execution modes:** The same C logic can execute as interpreted bytecode (`VM_CallInterpreted`), runtime-compiled native JIT (originally written in one day for x86 in August 1999), or native DLL/SO during debugging. Standalone embeddable forks like [jnz/q3vm](https://github.com/jnz/q3vm) demonstrate that the entire interpreter fits in a single dependency-free `vm.c` file requiring only four host callbacks (`Com_malloc`, `Com_free`, `Com_Error`, `systemCalls`) and using GCC computed gotos for interpreter speed.
- **Centralized event queue:** Every hardware and network input (keyboard, mouse, OS messages, UDP sockets) is normalized into `sysEvent_t eventQue[256]` before dispatch, simplifying deterministic recording and demo replay ([Fabien Sanglard, Architecture](https://fabiensanglard.net/quake3/index.php)).

### QVM Security & Toolchain Pitfalls

- **Legacy `q3asm` JIT bug (`-vq3`):** `ioquake3` defaults `q3asm` to an updated QVM format fixing an x86 VM JIT optimizing-pass bug; targeting original commercial Q3A binaries requires passing `-vq3` ([ioquake/ioq3](https://github.com/ioquake/ioq3)).
- **JIT register-aliasing & architecture bugs:** Even in late 2026, `Quake3e` shipped QVM-JIT fixes for potential clobbering of aliased registers during sign-extension optimizations, refactored `VM_x86` `MACRO_OPTIMIZE` (now default-on), and fixed `ppc64`/`ppc64le` QVM `OP_LOAD1`/`OP_LOAD2` to zero-extend instead of sign-extend ([Quake3e Releases](https://github.com/ec-/Quake3e/releases)). Maintaining custom per-ISA JITs is a chronic security surface compared to delegating to audited Wasm runtimes (`wasmtime` / `wasmi`).

## 3. Snapshot-Delta UDP Networking & Trade-Offs

id Tech 3's `NetChannel` runs strictly over **UDP/IP** (no TCP in the gameplay loop) with mutually exclusive pre-shared-key encryption or pre-computed **Huffman compression** ([Fabien Sanglard, Network Model](https://fabiensanglard.net/quake3/network.php)):

1. **32-snapshot ring buffer per client:** The server copies the master gamestate into the client's next cycling history slot and diffs it against the client's last acknowledged snapshot (or an all-zero "dummy" snapshot on connect or after packet-loss wrap-around).
2. **Macro-driven C memory introspection:** A `netField_t` table maps each `entityState_t` struct field name, byte offset, and bit width; unchanged fields emit a single `0` bit, while changed fields emit `1` plus the packed value.
3. **Known trade-offs & failure modes:**
   - **Server RAM footprint:** Retaining 32 full gamestates per client is memory-hungry (Fabien Sanglard measured ~8 MB for 4 players in the original engine) ([Fabien Sanglard, Network Model](https://fabiensanglard.net/quake3/network.php)).
   - **PVS pop-in & latency sensitivity:** Fast players crossing Potentially Visible Set (PVS) vis-brushes under high latency can appear abruptly; client interpolation (`cg.snap` to `cg.nextSnap`) adds inherent visual delay (e.g., ~50 ms behind even at 5 ms ping), which later mods ("Unlagged") mitigated via server-side entity rewind (`G_RewindEntities`) ([HN Discussion of Q3 Network Model](https://news.ycombinator.com/item?id=42218532)).

## 4. 2025–2026 Ecosystem State (`ioquake3`, `Quake3e`, `q3js`, `q3now`)

| Project / Fork | Latest Verified State | Rendering & Platform Backends | Key Differentiators & Notes |
| --- | --- | --- | --- |
| **[`ioquake3`](https://github.com/ioquake/ioq3)** | Active rolling `main` (CMake) | SDL2, OpenGL2 + OpenGL ES (`r_preferOpenGLES`), OpenAL, Emscripten WASM (`ioquake3.html`) | Reference conservative base; `.pk3dir` uncompressed mapper workflow, VoIP/Mumble, `com_standalone 1`, GPLv2 |
| **[`Quake3e`](https://github.com/ec-/Quake3e/releases)** | **2026-10-14** release | Optimized **Vulkan** (derived from [Kenny Edition](https://github.com/kennyalive/Quake-III-Arena-Kenny-Edition/releases)) + OpenGL, optional SDL2, `ppc64`/`ppc64le`, MoltenVK | Per-pixel dynamic lighting, reversed depth buffer, merged lightmap atlases, `VK_PRESENT_MODE_FIFO_LATEST_READY_EXT`, dedicated swapchain render-finished semaphores, reworked Zone allocator, up to 20,000 maps/dir, server DoS protection, QVM-JIT fixes |
| **[`q3js`](https://github.com/lklacar/q3js)** | Active browser deployment ([q3js.com](https://q3js.com/quake-3-webassembly)) | Emscripten WASM + OpenGL 2 on HTML5 canvas | IndexedDB persistent asset manifest cache; **WebSocket-to-UDP gateway** bridging browser sessions to standard dedicated Q3 UDP servers |
| **[`q3now`](https://github.com/eser/q3now)** | 2026 competitive mod | **SDL3** (video, audio, input) + gamepad/controller support | Demonstrates upstreaming SDL3 input/gamepad modernization onto the `ioquake3` base |

## 5. Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

1. **Host-Guest ABI validation for Roc Arcade:** QVM's strict **single-entry (`vmMain`) + negative-ID syscall trap + zero dynamic linking + static linear memory** architecture confirms that complex, high-FPS 3D arcade games need only a tiny, well-defined host surface—matching Roc's platform/application separation without incurring custom per-ISA JIT security bugs (use Wasm or compiled Roc host platforms instead of a bespoke JIT).
2. **State-delta networking vs. pure rollback:** For 2–4 player fighting/arcade games, deterministic rollback (`GGRS` / `Easel`) remains ideal, but for **>4-player arena games or drop-in spectator rooms** on `id` / Cloudflare Workers, id Tech 3's **ring-buffered snapshot-delta + field-offset bitmask + WebSocket/WebTransport gateway** (`q3js` pattern) is far more resilient to late joins and asymmetric packet loss.
3. **Browser packaging pattern (`q3js` + `.pk3dir`):** Pairing uncompressed directory-tree authoring (`.pk3dir`) during local dev with content-addressed manifest caching in **IndexedDB** (`q3js`) maps cleanly to `developing-today/code`'s browser arcade distribution and Nix/Cloudflare asset pipelines.
4. **License boundary:** Because `ioquake3` and `Quake3e` are **GPLv2**, any direct code reuse imposes copyleft obligations; treat id Tech 3 as an **architectural reference** (and standalone testbed via `com_standalone 1`) rather than linking GPLv2 engine code into permissively licensed Roc Arcade host runtimes.

## 6. Related Research Catalog Entries

- [EDuke32, Raze, and Build Engine (1995–2026): 2.5D Portal-Sector Architecture, CON Fixed-Point VM, Vulkan/MoltenVK, and BuildLic vs. GPLv2 Boundary](./eduke32-raze-and-build-engine-1995-2026-25d-portal-sector-architecture-con-fixed-point-vm-tsprite-mapster32-vulkan-moltenvk-and-buildlic-vs-gplv2-boundary-for-roc-arcade-2026.md)
- [UZDoom 5.0 (GZDoom Fork): ZScript, MBF21/ID24, Security Fixes, and GPLv3 Governance](./uzdoom-50-gzdoom-fork-zscript-mbf21-id24-security-fixes-and-gplv3-governance-for-roc-arcade-2026.md)
- [wasmcart v0.4.7 (ABI v4): Sandboxed `.wasc` Cartridges, GLES3/WebGPU, Deterministic Replay, and `romdev` Harness](./wasmcart-v047-abi-v4-sandboxed-wasc-cartridges-gles3-webgpu-deterministic-replay-and-romdev-harness-for-roc-arcade-2026.md)
- [WASM-4 and Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64KB ROMs, `wasmi` Handhelds, and Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
- [GGRS and Wasm Deterministic Rollback Netcode (2025–2026): Safe Rust GGPO, State Checksums, and Byte-Diff Desync Debugging](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)
- [Easel (Dec 2026): 100% Incremental Rollback Netcode, Exponential Flattening, Audio Slip, and Language-Level Determinism vs. GGRS](./easel-dec-2026-100pct-incremental-rollback-netcode-exponential-flattening-audio-slip-and-language-level-determinism-vs-ggrs-for-roc-arcade-2026.md)
