# Research Library Status — Lane 3 (`languages-apps-runtimes`) — Batch `b053`

- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b053`
- **Published At**: `2026-12-24T07:48:00Z`
- **Base Commit**: `e4c5b722b30fdc00d67214fdd772b05e7862f5b6`
- **Bundle**: `research-library-lane3-b053-v1`
- **Tracking**: `Refs #20785`

## Completed & Refreshed Items (`b053`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `wasmtime-component-model-wasi-03-async-and-jco-2026-refresh` | WebAssembly & Runtimes | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `extism-v112-to-wasmtime-48-lts-...`, `rust-195-to-1100-1-...`, `wasi-03-completion-async-and-wasip3-plugin-abi-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **WASI `0.3.0`** (ratified June 11, 2026) adds completion-based `stream<T>`, `future<T>`, and `async func` to the Canonical ABI, removes `wasi:io`, collapses `wasi:http` from 9 resources to 2, and ships by default in **Wasmtime 46+**, `jco`, `wit-bindgen 0.46+`, and stable **Rust `1.100`** (`wasm32-wasip3`). | Verify Wasmtime fuel/epoch interruption semantics across suspended WASI 0.3 async tasks. |
| `nix-lix-and-cloudflare-r2-binary-cache-2026` | Build Systems & Toolchains | `languages-apps-runtimes` | `r2` (new) | `2026-12-24` | `2027-06-24` | `patchelf-019-to-0193-...`, `lix-295-parser-hygiene-and-attic-r2-cache-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **Lix `2.95`** (*Kakigōri*) adds `rust-monocrate`, moves daemon cache to `/var/cache/nix`, removes `fetch-closure`/CA derivations, and hardens parser rules (`ancient-let`, `rec-set-overrides`); **Attic + Cloudflare R2** gives zero-egress content-defined chunked (`16 KB`–`256 KB`, `zstd`) Nix binary caching. | Run `lix 2.95` flake lint across `developing-today/code` and measure Attic dedup on Rust/Zig/Roc closures. |
| `android-17-art-16kb-page-size-and-rust-jni-abi-2026` | Android & Native ABI | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `android-16kb-page-size-enforcement-...`, `mimalloc-v361-to-v372-...`, `android-pre-feb-2027-16kb-allocator-and-zram-checklist-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **Feb 1, 2027** Play Store 16 KB enforcement deadline is ~5 weeks away; Dec 9, 2026 Android guidance adds **5 custom-allocator & ZRAM rules** (`sysconf(_SC_PAGESIZE)` thresholds, dense-first slabs, 16 KB span alignment, immediate `madvise(MADV_DONTNEED)` on `> 64 KB` cached buffers, and zero-on-free for ZRAM). | Audit `id` & ROC Arcade native crates for hard-coded `4096` assumptions and 16 KB APK zip alignment. |

## Starter Drafts Added (`b053`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `wasi-03-completion-async-and-wasip3-plugin-abi-starter` | WebAssembly & Runtimes | `languages-apps-runtimes` | `r1` | `2026-12-24` | `2027-03-24` | `wasmtime-component-model-wasi-03-async-and-jco-2026-refresh` |
| `lix-295-parser-hygiene-and-attic-r2-cache-starter` | Build Systems & Toolchains | `languages-apps-runtimes` | `r1` | `2026-12-24` | `2027-03-24` | `nix-lix-and-cloudflare-r2-binary-cache-2026` |
| `android-pre-feb-2027-16kb-allocator-and-zram-checklist-starter` | Android & Native ABI | `languages-apps-runtimes` | `r1` | `2026-12-24` | `2027-03-24` | `android-17-art-16kb-page-size-and-rust-jni-abi-2026` |

## Newly Queued Items for Lane 3 (`lane3-b054+`)

1. **`cranelift-2026-rustc-codegen-cranelift-and-wasm-jit-performance`** (`queued`, priority: high) — Evaluate `rustc_codegen_cranelift` late-2026 dev-build speedups alongside `Wild` / `lld 23` linkers.
2. **`zig-016-to-017-c-abi-dll-and-roc-platform-host-patterns-2026`** (`queued`, priority: high) — Deep-dive Zig `0.16`–`0.17` `std.Io`, self-hosted x86_64 backend, and `.def` DLL import libraries for `Roc 0.1.0` platform hosts.
3. **`rust-async-closures-and-io-uring-compio-vs-tokio-late-2026`** (`queued`, priority: medium) — Compare Rust thread-per-core `io_uring` runtimes (`compio`, `monoio`, `glommio`) vs. Tokio for Fleet high-throughput network services.
4. **`llvm-bolt-and-propeller-post-link-optimization-for-rust-cli-2026`** (`queued`, priority: medium) — Benchmark BOLT vs. Propeller post-link layout optimization for `id` and compiler-heavy CI binaries.
