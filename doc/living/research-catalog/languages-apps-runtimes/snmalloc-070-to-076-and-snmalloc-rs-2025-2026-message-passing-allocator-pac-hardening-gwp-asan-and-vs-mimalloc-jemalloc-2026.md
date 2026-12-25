# `snmalloc` (`0.7.0`–`0.7.6`, `2025`–`2026`) & `snmalloc-rs`: Message-Passing Allocator, ARM64 PAC Hardening, GWP-ASan & Trade-Offs vs. `mimalloc v3` / `jemalloc`

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b050`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Rust Allocators 2026 (`jemalloc`, `mimalloc v3`, `musl`/`glibc` RSS)](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)
  - [Rust Global Allocator Benchmark (`mimalloc v3` vs. `jemalloc`)](./rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet.md)
  - [Starter: `snmalloc 0.7.6` GWP-ASan & 16 KB Page Allocator Eval for `id` and `fleet`](./starter-snmalloc-076-gwp-asan-and-16kb-page-allocator-eval-for-id-and-fleet-2026.md)

## 1. Executive Summary

Microsoft Research's [`snmalloc`](https://github.com/microsoft/snmalloc/releases) is a security-oriented, message-passing memory allocator designed for high-contention cross-thread producer/consumer workloads (where thread A allocates and thread B frees). Across the `0.7.0`–`0.7.6` release line (`2025`–`2026`), `snmalloc` added C23 allocation APIs, ARM64 Pointer Authentication (PAC) protection for free lists, pluggable secondary allocator hooks (enabling GWP-ASan sampling and Windows detours), configurable CMake page sizes, RISC-V timing support, and synchronized Rust bindings (`snmalloc-rs` / `snmalloc-sys` [`v0.7.6`](https://lib.rs/memory-management), ~176K downloads).

## 2. Architecture & `0.7.x` Evolution

- **Message-Passing Remote Frees**: Instead of taking locks on remote arenas when freeing memory allocated on another thread, `snmalloc` batches remote deallocations into lock-free per-allocator message queues drained by the owning thread. `0.7.6` specifically improved concurrent queue draining ([snmalloc Releases](https://github.com/microsoft/snmalloc/releases)).
- **Security Hardening**:
  - **ARM64 PAC Free-List Protection**: Protects internal free-list pointers on AArch64 platforms with Pointer Authentication Codes against heap-corruption pointer forging.
  - **Secondary Allocator / GWP-ASan Integration (`#737`, `#758`, `#774`)**: Templated secondary allocator hooks allow low-overhead probabilistic use-after-free / buffer-overflow sampling (GWP-ASan) in production binaries and support Windows detours for default allocator override.
  - **Bounds & Fuzzing CI**: `check_bounds` refactoring (`#756`) and continuous fuzzing in CI (`#688`, `#690`) hardened `memmove` and pagemap reservation edge cases (`#757`).
- **Rust & Toolchain Support**:
  - `snmalloc-rs` and `snmalloc-sys` `0.7.5`–`0.7.6` (`#868`, `#887`) expose expanded memory usage statistics in Rust and fixed `build_cc` option propagation (`#873`).
  - CMake page-size configurability (`#664`) allows explicit compilation for 16 KB page environments (Apple Silicon, Android 16 KB, ARM64 Linux).
  - Experimental `jemalloc` ABI compatibility tests were removed (`#770`), keeping `snmalloc` focused on standard C/C++/C23 and Rust `GlobalAlloc` surfaces.

## 3. Failure Modes & Trade-Offs vs. `mimalloc v3` & `jemalloc`

| Dimension           | `snmalloc 0.7.6`                                                                                                                    | `mimalloc v3`                                                          | `jemalloc`                                                            |
| :------------------ | :---------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------- | :-------------------------------------------------------------------- |
| **Core Strength**   | Cross-thread producer/consumer deallocation queues, ARM64 PAC, GWP-ASan hook                                                        | Low RSS, fast general-purpose throughput, simple C build               | Mature heap profiling (`jeprof`), predictable long-running server RSS |
| **Build Footprint** | C++20/C++17 toolchain required via `snmalloc-sys` (heavier cross-compile than pure C `mimalloc`)                                    | Pure C (`libmimalloc-sys`), fast musl/Nix cross-builds                 | Autotools/C build; heavier config matrix                              |
| **Known Caveat**    | **`0.7.0` wake-on-address bug**: Upstream strongly advises `>= 0.7.1` ([Releases](https://github.com/microsoft/snmalloc/releases)). | Watch RSS spikes on extreme producer/consumer imbalance without tuning | Slightly higher baseline memory on tiny CLI binaries                  |

## 4. Cross-Platform, Wasm & Android Implications

- **Android ARM64 (16 KB Pages)**: Configurable CMake page size (`#664`) and ARM64 PAC support make `snmalloc` technically viable on Android 16 KB devices, though its C++ build requirement adds NDK friction compared to `mimalloc` or Android's Scudo.
- **Wasm**: Not a target for `snmalloc` (relies on OS virtual-memory pagemaps/PAL); stick to `dlmalloc`/`talc` in Wasm.
- **Linux `fleet` & Nix**: Pairs cleanly with Nix-managed Clang/GCC toolchains; `vcpkg` tracks `snmalloc` (`0.7.4` in Oct 2026 [vcpkg Releases](https://github.com/microsoft/vcpkg/releases)).

## 5. Concrete Relevance to `developing-today/code`

- **`id` & `fleet` Async Services**: Multi-threaded Tokio/NATS/Iroh workloads frequently allocate request buffers on I/O threads and drop them on worker threads—the exact pattern `snmalloc`'s message-passing queues optimize.
- **Production Safety**: The `0.7.x` GWP-ASan secondary allocator hook is a compelling option for staging/canary `fleet` daemons to catch FFI/unsafe heap corruption without paying full AddressSanitizer overhead.

## 6. Verification & Epistemic Status

- **Verified facts**: `0.7.0`–`0.7.6` changes, GWP-ASan `#737`/`#774`, PAC free-list, C23 API, `0.7.1` wake-on-address warning, CMake page-size `#664`, `snmalloc-rs 0.7.6` ([microsoft/snmalloc Releases](https://github.com/microsoft/snmalloc/releases), [Lib.rs](https://lib.rs/memory-management), [vcpkg Releases](https://github.com/microsoft/vcpkg/releases)).
- **Open gap**: Head-to-head RSS and p99 tail-latency benchmarks of `snmalloc-rs 0.7.6` vs. `mimalloc v3.7.2` on `id` / `fleet` musl binaries remain to be measured in CI.
