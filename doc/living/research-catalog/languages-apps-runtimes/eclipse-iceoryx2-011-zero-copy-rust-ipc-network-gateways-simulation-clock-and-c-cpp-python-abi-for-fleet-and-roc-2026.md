# Eclipse iceoryx2 v0.11.0: Daemon-Less Zero-Copy Rust IPC, Link Gateways, Simulation Clock, and Cross-Language ABI for `fleet` and `roc` (2026)

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Batch**: `research-library-lane3-b083-v1`
- **Researched**: 2026-12-25
- **Status**: Active reference (grounded in Eclipse `iceoryx2` `v0.11.0`, released December 23, 2026, and NVIDIA Holoscan SDK `5.0`, launched October 2026)
- **Primary Sources**:
  - [Eclipse iceoryx2 GitHub Repository](https://github.com/eclipse-iceoryx/iceoryx2)
  - [iceoryx2 v0.11.0 Release Notes (`doc/release-notes/iceoryx2-v0.11.0.md`)](https://github.com/eclipse-iceoryx/iceoryx2/blob/main/doc/release-notes/iceoryx2-v0.11.0.md)
  - [iceoryx2 v0.11.0 Community Announcement (Dec 23, 2026)](https://community.iceoryx.io/t/iceoryx2-0-11-released-network-communication-gateways-and-a-simulation-clock/42)
  - [The iceoryx2 Book](https://ekxide.github.io/iceoryx2-book/main/)
  - [Eclipse iceoryx Official Site](https://iceoryx.io/)
  - [iceoryx2 v0.9.0 Release Notes (May 18, 2026)](https://ekxide.io/blog/iceoryx2-0.9-release)
  - [Introducing Holoscan 5: The Transparent Runtime for Physical AI (Oct 20, 2026)](https://nvidia-holoscan.github.io/blog/2026-10-20-holoscan-5-launch/)
  - [Holoscan SDK 5 Architecture & Technologies (HoloMQ + iceoryx2)](https://docs.nvidia.com/holoscan/sdk-user-guide/introduction/relevant-technologies)
  - [Holoscan SDK Yocto on Jetson (`nvidia-holoscan/meta-iceoryx2`)](https://docs.nvidia.com/holoscan/sdk-user-guide/yocto)

---

## Executive Summary

Eclipse **iceoryx2** (dual-licensed Apache-2.0 / MIT) is the Rust-native successor to C++ `iceoryx classic`, engineered as a fully decentralized, **daemon-less**, zero-copy shared-memory data plane with zero background threads and a syscall-free hot path (vendor-reported `< 1 µs` flat latency independent of payload size, ~`100 ns` local publish/receive). Across 2026 (`v0.9.0` → `v0.10.0` → `v0.11.0`, shipped December 23, 2026), `iceoryx2` crossed three major architectural thresholds:

1. **Formalized concurrency & memory safety**: `v0.11.0` added **Kani** formal proofs in CI (`#2317`) for alignment math, bump allocation, and `PointerOffset`, plus **Loom** concurrency model checking (`#1178`) across its lock-free SPSC/MPMC queues—catching and fixing real data races in `UniqueIndexSet` (`#2275`) and `SafelyOverflowingIndexQueue` (`#2288`).
2. **Domain-boundary bridging via `iceoryx2-link`**: Replaced the legacy gateway core with a unified `Link` abstraction (`iceoryx2-link`, `iceoryx2-link-gateway`, `iceoryx2-link-adapter`, `#1977`) supporting both tunnels (receiving wire bytes directly into loaned shared-memory samples `#2010`) and protocol gateways (now including **request-response** propagation `#818`, an **`rmw_zenoh`** ROS 2 adapter `#2272`, and reflection-based FlatBuffers translation with structural overlays and multi-version schema matching `#1896`/`#2226`/`#2276`). Serialization happens only at the network boundary when a remote participant subscribes, preserving the ~`100 ns` local shared-memory hot path.
3. **Deterministic Simulation Clock & Cross-Language ABI maturity**: Added a pluggable `clock` concept (`#2100`) abstracting time for all time-dependent operations, `UserTrigger` (`#2094`) for thread-safe `WaitSet` wakeups across Rust/C/C++/Python without heap allocations (`#2390`), and free-threaded Python stable ABI (`abi3t`, CPython 3.15+) Linux `aarch64` wheels (`#2201`) with lifetime-safe read-only `memoryview` borrows (`#2387`).
4. **Tier-1 production validation**: In October 2026, **NVIDIA Holoscan SDK 5.0** replaced its legacy GXF/UCX execution layer with **HoloMQ**, combining `iceoryx2` shared-memory publish–subscribe with CUDA Virtual Memory Management (VMM) IPC and DLPack zero-copy tensors.

For `developing-today/code`, `iceoryx2` is directly relevant as a local high-throughput data plane between co-located `fleet` host daemons, native/Rust sidecars, and `roc` host/platform processes—where Unix domain sockets or NATS loopback incur avoidable copies and kernel transitions—while cleanly handing off cross-node traffic to NATS/Iroh/Zenoh at the link boundary.

---

## Core Architecture & 2026 Release Trajectory

### Daemon-Less Shared-Memory Design

Unlike `iceoryx classic` (which required the central `RouDi` broker daemon), `iceoryx2` coordinates participants exclusively through lock-free shared-memory control structures and OS filesystem/shared-memory primitives:

- **Zero central broker, zero background threads**: Processes discover services and manage chunk lifetimes peer-to-peer; there is no single daemon bottleneck or crash domain.
- **Four decoupled messaging patterns** (separating data-flow from control-flow/kernel wakeups):
  - **Publish–Subscribe**: Pre-allocated shared-memory pools with loaned samples (`loan_uninit` / placement-new containers in `iceoryx2-bb-containers`), reference-counted across subscribers, and zero payload copies.
  - **Request–Response**: Typed zero-copy RPC over shared memory; `v0.11.0` adds slice truncation (`#2114`, `#2122`) so producers can loan a max-capacity slice and transmit only the populated prefix without reallocating.
  - **Events (`WaitSet` + `Listener`/`Notifier`)**: Decoupled wakeup notifications multiplexed via `WaitSet`. In `v0.11.0`, `WaitSet` is constructed via `node.waitset_builder().create()?`, supports heap-free wakeups (`#2390`), and gains `UserTrigger` (`#2094`)—a process-local socket-pair trigger that wakes a `WaitSet` from any thread in Rust, C, C++, or Python.
  - **Blackboard**: Shared-memory key-value store for low-latency configuration and state snapshots.
- **Decentralized crash recovery**: Introduced in `v0.9.0` (May 2026) via a lock-free robust unique index set so indices and chunks leaked by a crashed peer can be reclaimed without a central daemon; `v0.11.0` further removes service tags only after service resources are torn down (`#2144`) and deduplicates concurrent teardown (`#2302`).

### 2026 Release Arc (`v0.9.0` → `v0.11.0`)

| Release                  | Date         | Key Capabilities                                                                                                                                                                                                                                                                                             |
| :----------------------- | :----------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.9.0`**             | May 18, 2026 | Experimental `no_std` bare-metal test runner (over POSIX abstraction), decentralized crash recovery for leaked indices, C++20 `source_location` diagnostics.                                                                                                                                                 |
| **Mid-2026 Foundations** | Jun–Jul 2026 | Cross-language memory-layout-compatible data types (Jun 14, 2026) and `ByteAtomic` safe byte-wise atomic wrapper for lock-free primitives (Jul 27, 2026).                                                                                                                                                    |
| **`v0.10.0`**            | Sep 18, 2026 | Full FlatBuffers integration, zero-copy IPC with unbounded/dynamic data segments, robust events.                                                                                                                                                                                                             |
| **NVIDIA Holoscan 5.0**  | Oct 20, 2026 | NVIDIA adopts `iceoryx2` inside **HoloMQ** (paired with CUDA VMM IPC) as the replacement for GXF/UCX, publishing `nvidia-holoscan/meta-iceoryx2` Yocto recipes for Jetson AGX Thor.                                                                                                                          |
| **`v0.11.0`**            | Dec 23, 2026 | Unified `iceoryx2-link` architecture (tunnels + gateways), request-response gateway propagation, `rmw_zenoh` ROS 2 gateway, FlatBuffers reflection + overlays + schema version matching, pluggable `clock` concept (Simulation Clock), `UserTrigger`, Kani & Loom verification in CI, `abi3t` Python wheels. |

---

## Deep Dive: What Changed in `v0.11.0`

### 1. Network Communication & Unified `iceoryx2-link` Gateways

`v0.11.0` retired the standalone `iceoryx2-gateway` crate (`#1977`) in favor of a layered **Link** architecture (`iceoryx2-link`, `iceoryx2-link-gateway`, `iceoryx2-link-adapter`, `iceoryx2-link-backend`):

- **Separation of local domain vs. remote boundary**: A `Link` attaches to a local `Node` and bridges services across the shared-memory domain boundary using either a **tunnel** (homogeneous `iceoryx2`-to-`iceoryx2` transport over a network, writing incoming wire bytes directly into loaned shared-memory samples `#2010`) or a **gateway** (heterogeneous protocol bridge via `Gateway::new(adapter, mapping, translator)`).
- **Zero-penalty local fast path**: Local processes continue exchanging shared-memory pointers at ~`100 ns` with zero serialization; transcoding and network I/O occur strictly when a remote participant subscribes or invokes a bridged service.
- **Request–Response & `rmw_zenoh` bridging**: Gateways now propagate request-response services (`#818`), queue remote client requests when the link client hits its active request limit (`#2347`), and ship a dedicated adapter/gateway for ROS 2 on `rmw_zenoh` (`#2272`).
- **FlatBuffers reflection & schema evolution**: For heterogeneous gateways, `v0.11.0` adds reflection-based FlatBuffers translation (`#1896`), structural overlays (`#2226`) to translate between differing table layouts, root-type recording (`#2209`), and compatibility matching across different schema versions (`#2276`).

### 2. Pluggable Clock Concept & Simulation Clock

Issue `#2100` introduces a `clock` concept that abstracts the source of time for every time-dependent `iceoryx2` operation (timeouts, deadlines, timestamps, and `WaitSet` waits). This unlocks **deterministic simulation clocks**—critical for hardware-in-the-loop (HIL) testing, accelerated replay, and deterministic agent/game-engine harnesses where wall-clock jitter would otherwise break reproducibility.

### 3. Formal Verification, Zero-Allocation Hot Paths & Footprint Cuts

- **Kani & Loom in CI**: `v0.11.0` runs **Kani** bounded model-checking proofs (`just verify sdk kani`, `#2317`) on `math::align` (now division-free for power-of-two alignments `#2334`), the bump allocator (fixing an alignment overflow bug), and `PointerOffset`, alongside **Loom** exhaustive thread-interleaving tests (`#1178`) on SPSC/MPMC index queues (`#2275`, `#2288`).
- **Allocation-free runtime operations**: Loans for samples, requests, and responses (`#2035`) and `WaitSet` wakeups (`#2390`) no longer perform heap allocations.
- **Lower memory & FD pressure**: Used-chunk lists are bit-packed (`8x` smaller `#2280`), refcounts for grown data segments allocate lazily (`#2078`), and static/dynamic storage file descriptors are closed immediately after `mmap` (`#2082`, `#2098`)—preventing FD exhaustion in dense multi-service nodes.

### 4. Cross-Language ABI: Rust, C, C++, C#, and Free-Threaded Python

`iceoryx2` exposes a C ABI (`iceoryx2-ffi-c`) layered with ergonomic C++, C#, and Python bindings, built with Cargo, CMake, Bazel 8 (`rules_rs`, `#2057`/`#2188`), or `colcon`:

- **Safe cross-language shared-memory types**: Relies on `#[repr(C)]`, fixed-size relocatable containers (`iceoryx2-bb-container`), `ByteAtomic`, and `AtomicCopy` for `RelocatableOption` (`#2271`), eliminating pointers that cannot cross process virtual address spaces (`RelocatablePointer` intentionally removed `Clone` in `#2124`).
- **Python free-threaded (`abi3t`) & borrow safety**: `v0.11.0` publishes Linux `aarch64` and free-threaded stable ABI (`abi3t`, CPython 3.15+) wheels (`#2201`), bundles `.pyi` type stubs (`#935`), and fixes Python `memoryview` / slice lifetime hazards (`#2387`) so received shared-memory samples stay pinned as long as any Python view references them—and remain strictly read-only.
- **C/C++ hardening**: Closed 48-byte `WaitSet` builder leaks (`#2222`), unconsumed builder leaks (`#2223`), and fixed full-length attribute key/value truncation (`#2355`).

---

## Trade-Offs, Failure Modes & Comparison Matrix

| Transport / Mechanism          | Primary Scope                             | Typical Local Latency                       | Payload Copies              | Broker / Daemon              | Best Fit vs. Limitations                                                                                                                                                                                                                      |
| :----------------------------- | :---------------------------------------- | :------------------------------------------ | :-------------------------- | :--------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Eclipse `iceoryx2 v0.11.0`** | Same-host IPC + `Link` gateway to network | **< 1 µs** (~100 ns hot path, flat w/ size) | **0** (shared memory loan)  | **None** (decentralized SHM) | Best for high-bandwidth / low-latency local sensor, tensor, audio/video, or multi-process runtime pipelines. Requires fixed/relocatable layouts or FlatBuffers; shared-memory trust boundary is per-OS permissions (`chmod`/`chown` `#2179`). |
| **Unix Domain Sockets (UDS)**  | Same-host IPC                             | ~5–20 µs (grows with size)                  | **2** (user→kernel→user)    | None                         | Universally supported, works across sandboxes/Android app boundaries with FD passing; degrades sharply on multi-MB frames.                                                                                                                    |
| **NATS / JetStream**           | LAN / WAN messaging & persistence         | ~50–200 µs (loopback TCP)                   | 2+ (serialization + socket) | `nats-server`                | Superior for cluster routing, auth/JWTs, JetStream durability, and leaf-node fan-out; unnecessary overhead for intra-host frame/tensor passing.                                                                                               |
| **Zenoh (`rmw_zenoh`)**        | LAN / WAN + SHM plugin                    | Low µs (SHM) to ms (WAN)                    | 0 (SHM) / 1–2 (net)         | Optional router              | Strong WAN/mesh discovery and queryables; `iceoryx2 v0.11.0` now bridges directly into `rmw_zenoh` via its link gateway rather than forcing an either/or choice.                                                                              |
| **`rkyv` over UDS / mmap**     | Zero-copy serialization                   | Depends on transport                        | 0 deserialization           | None                         | Great for persisted or wire-framed Rust-to-Rust payloads; lacks `iceoryx2`'s lock-free MPMC loan lifecycle, `WaitSet` multiplexing, and decentralized crash recovery.                                                                         |

### Key Constraints & Failure Modes to Watch

1. **Shared-memory trust boundary**: Processes sharing an `iceoryx2` service share read/write OS permissions on mapped segments. Do **not** expose raw `iceoryx2` shared memory across untrusted tenant boundaries; isolate untrusted plugins via Wasm/sandboxed boundaries or put a validating gateway/broker in front.
2. **Android & mobile sandboxing**: Standard Android apps face strict SELinux restrictions on `/dev/shm` and POSIX `shm_open` (Android prefers `ashmem`/`memfd_create` + Binder FD passing). Treat `iceoryx2` as a **Linux/macOS/Windows/QNX/FreeBSD/Jetson native host transport**, not a drop-in Android multi-APK IPC mechanism without a custom `memfd` transport layer.
3. **ABI & layout drift across languages**: Sharing raw `#[repr(C)]` structs across Rust, C/C++, Zig, or Roc requires strict alignment/padding verification—pair any cross-language `iceoryx2` payload crate with `abi-cafe` / `libabigail` (`abidiff`) or use `iceoryx2`'s FlatBuffers schema-versioned payloads when languages evolve independently.
4. **Windows & 32-bit caveats**: While `v0.11.0` fixed 32-bit Windows shared-memory sizing (`#1181`), DACL `DELETE` rights (`#2062`), and timed semaphore deadlines (`#2255`), Linux/POSIX remains the highest-maturity, lowest-jitter target.

---

## Relevance & Concrete Opportunities for `developing-today/code`

1. **`fleet` & local host data planes**: For co-located Rust services on homelab/edge Linux nodes (e.g., local video/telemetry/inference pipelines or `fleet` agents communicating with GPU workers), `iceoryx2` eliminates loopback serialization and kernel-copy overhead while bridging out to **NATS** or **Zenoh** only when remote nodes subscribe.
2. **`roc` native host / platform IPC**: Roc platforms expose a C ABI boundary to native host code. Rather than marshaling large buffers (game state snapshots, audio frames, or batch tensors) through JSON/UDS between a Roc host and a Rust/C++ companion engine, a thin C-ABI wrapper around `iceoryx2-ffi-c` can loan shared-memory buffers directly and validate layout compatibility with `abidiff`.
3. **Deterministic testing with `v0.11.0` Simulation Clock**: Using `iceoryx2`'s pluggable `clock` concept (`#2100`) enables deterministic integration tests for multi-process `fleet` or `roc` host pipelines—eliminating flaky sleep-based IPC timeouts in CI.
4. **Python ML/tool sidecars without GIL stalls**: With `v0.11.0` shipping free-threaded `abi3t` wheels (`#2201`) and safe read-only `memoryview` lifetimes (`#2387`), Python inference or evaluation scripts can consume zero-copy buffers from Rust producers without copying through NumPy/pickle or triggering use-after-free bugs.

---

## Related Research Catalog Entries

- [rkyv 0.8 & bytecheck: Zero-Copy Deserialization, Rancor, Alignment, and Wasm (2026)](./rkyv-08-and-bytecheck-2025-2026-zero-copy-deserialization-rancor-alignment-and-wasm-2026.md) — Complements `iceoryx2` when choosing between archived wire/disk serialization (`rkyv`) vs. live shared-memory loan pools and FlatBuffers overlays.
- [abi-cafe & libabigail `abidiff`: Cross-Compiler C ABI Verification for Rust, Zig, and Roc DLL Boundaries (2026)](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md) — Essential verification tooling for validating `#[repr(C)]` payloads shared over `iceoryx2-ffi-c` across Rust, C/C++, Zig, and Roc.
- [stabby 72.1.16 & Rust ABI-Stable Plugin Boundaries (2026)](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md) — Contrasts in-process dynamic-library (`libloading`) ABI boundaries with `iceoryx2`'s out-of-process crash-isolated shared-memory boundary.
- [Diplomat 0.12–0.15: Zero-IDL Rust C-ABI FFI for Kotlin, C++, Wasm, and ICU4X (2026)](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md) — Reference pattern for exposing safe, ergonomic C/C++/Python/Kotlin FFI wrappers comparable to `iceoryx2`'s language bindings.
- [Rust Completion I/O (2026): compio, monoio, tokio-uring, Thread-per-Core, and Tail Latency](./rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md) — Pairs with `iceoryx2` when designing thread-per-core local pipelines (`io_uring` for disk/network ingress + `iceoryx2` for zero-copy intra-host handoff).
