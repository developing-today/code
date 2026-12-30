# Research Library Status — Lane 3 Batch 016 (`languages-apps-runtimes`)

- **Series ID**: `research-library-lane3-b016-v1`
- **Date**: 2026-12-21
- **Tracking**: Refs #20785
- **Base Commit**: `00110e58090a538f7df11bcfc8dbe5abcd60a302`

## Batch 016 Deliverables (7 Files, 100% File-Disjoint)

### Deep Research (`r2`)

1. `doc/living/research-catalog/software-tools/roc-zig-compiler-rewrite-architecture.md` — Roc's Rust-to-Zig compiler rewrite (dev compile speed, Zig's custom `x86_64` backend & `musl`/LLVM tooling, `basic-cli` migration branches, and pinning `roc-nightly` against `Builtin.roc`).
2. `doc/living/research-catalog/topics-concepts/linux-io-uring-rust-runtimes-seccomp.md` — Linux `io_uring` multishot receive / buffer rings / `zcrx`, Rust owned-buffer cancellation vs. `AsyncRead` (`glommio`, `monoio`, `compio`), and Android/Docker/containerd default seccomp blocking.
3. `doc/living/research-catalog/topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md` — Rust `extern "C"` safe abort vs. `extern "C-unwind"` (RFC 2945), allocator ownership across DLLs, and Mozilla UniFFI 0.33.x zero-copy `&[u8]`/`&mut [u8]` (`java.nio.ByteBuffer`/`Data`) + `uniffi-bindgen-kotlin-jni`.

### Newly Queued Starter Drafts (`r1`)

4. `doc/living/research-catalog/software-tools/samply-perf-tracy-low-overhead-profiling.md` — `samply` + Firefox Profiler, `[profile.profiling]` frame pointers, and Tracy frame timelines.
5. `doc/living/research-catalog/software-tools/mozilla-uniffi-kotlin-swift-rust-bindings.md` — Direct Kotlin JNI vs. JNA, `uniffi_parse_rs`, and Gobley Kotlin Multiplatform.
6. `doc/living/research-catalog/topics-concepts/memory-allocators-mimalloc-jemalloc-rpmalloc-rust-zig.md` — `mimalloc`/`jemalloc`/`rpmalloc` vs. `musl`/`glibc` and 16 KB page reclamation.

### Tracker

7. `doc/living/research-catalog/STATUS-lane3-b016.md` — This batch status tracker.

## Next Queue Candidates (Lane 3 Batch 017+)

- Promote `samply-perf-tracy-low-overhead-profiling.md`, `mozilla-uniffi-kotlin-swift-rust-bindings.md`, and `memory-allocators-mimalloc-jemalloc-rpmalloc-rust-zig.md` from `r1` → `r2`.
- Deep-dive Mold / Wild fast ELF linkers & Rust `cranelift` dev codegen for sub-second edit-compile-test loops.
