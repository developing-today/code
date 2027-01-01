# mimalloc v3.7.3 Official Rust Crate Takeover and Zig Master Dec 2026 (`#37912`) Refresh

- **Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Batch:** `research-library-lane3-b222-v1`
- **Status:** completed (producer-complete, statically audited; `compiled_by_producer: false`)
- **Researched at:** `2027-01-01`
- **Next refresh:** `2027-02-01`
- **Issue refs:** `Refs #20785`
- **Related sibling articles:**
  - [mimalloc v3.7.2 theap exit fixes, `MI_ENV_PREFIX`, and Swift/C23 ABI refresh](./mimalloc-v372-nov-2026-theap-exit-fixes-mi-env-prefix-and-swift-c23-abi-2026-refresh.md)
  - [mimalloc v3.7.2 env-prefix and thread-exit audit starter](./mimalloc-v372-env-prefix-and-thread-exit-audit-for-id-starter.md)
  - [tikv-jemallocator 0.8, jemalloc 5.4.0, and RustFS mimalloc v3 Allocator API audit](./tikv-jemallocator-08-jemalloc-540-dec-2026-and-rustfs-mimalloc-v3-allocator-api-audit-2026.md)
  - [Zig 0.18-dev late 2026 refresh](./zig-018-dev-late-2026-fp-float-formatting-partial-precedence-package-conflicts-and-naked-package-paths-for-roc-and-id-2026.md)
  - [Zig 0.16 to 0.17-dev refresh (`addTranslateC`, self-hosted x86-64 backend)](./zig-016-to-017-dev-2026-refresh-self-hosted-x86-64-backend-30ms-elf-linker-14ms-build-system-and-addtranslatec-2026.md)
  - [Rust 1.101 Dec 2026 release audit](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)

## 1. Microsoft `mimalloc` v3.7.3 (Dec 22, 2026) and Official Rust Crate Stewardship

Verified from [microsoft/mimalloc](https://github.com/microsoft/mimalloc), [microsoft/mimalloc releases](https://github.com/microsoft/mimalloc/releases), and [crates.io/crates/mimalloc](https://crates.io/crates/mimalloc) (with companion `v2.5.6` and `v1.15.6` maintenance releases):

- **First-party Rust crate takeover (`#1526`):** `microsoft/mimalloc` now publishes the `mimalloc` and `libmimalloc-sys` crates directly, assuming stewardship from Octavian at `purpleprotocol/mimalloc_rust` (2019–2026). Upgrade path is `[dependencies] mimalloc = "3"`. The two-crate split remains: `libmimalloc-sys` builds/links the C library and exposes raw bindings, while `mimalloc` exposes `MiMalloc`, arenas, safe helpers, and re-exports raw bindings as `mimalloc::sys`.
- **In-place large reallocation & reservation API:** `v3.7.3` allows in-place expansion of large reallocations (using `mremap` when available) and introduces `mi_malloc_reserve` for upfront virtual address space reservation so large reallocations can expand in place even on platforms without `mremap`.
- **Memory layout, platform, and security fixes:**
  - Detects virtual address bits on Apple targets (`#1547`) and uses a smaller arena reserve on iOS and 32-bit systems.
  - Enables batched cross-thread freeing by default and stops placing page metadata in front of pages by default.
  - Fixes a slice-purge bug where a slice could remain unpurged indefinitely, improves fork support and cache associativity contention, improves musl support (`#1550`), allows size-suffix forms for `guarded_min`/`guarded_max`, and lands bug and security fixes attributed to Swarm.
- **Rust v3 crate breaking/behavioral changes:**
  - `mimalloc` v3 is always used; the `v2` feature is ignored (use `mimalloc = "0.1"` for v2), and `extended` and `arena` features are ignored because the full API is always enabled.
  - Security hardening is opt-in via `features = ["secure_basic"]` (guard pages, randomization, encoded free lists, double-free detection).
  - `MiMalloc::stats_json()` is replaced by `mimalloc::stats_json() -> Option<MiString>` (dereferencing to `&str`).
  - `Arena` requires `Arena::min_size()` of 32 MiB on 64-bit targets, aligned to `Arena::min_alignment()` (256 MiB on 64-bit, or 64 KiB with `secure`/`secure_checked`). Arenas live until process exit.
  - In `libmimalloc-sys`, `mi_rezalloc` and `mi_recalloc` (plus heap/aligned variants) now take old size/count after the pointer; callback types like `mi_output_fun` are plain function types wrapped in `Option`.
- **Community metrics note (third-party tracker):** [XERJ's mimalloc guide](https://xerj.org/rust/mimalloc-rust-global-allocator-guide) reports 100,215,186 total crates.io downloads and MSRV Rust 1.65 as of Dec 26, 2026 (still listing `purpleprotocol/mimalloc_rust` metadata during the transition window — treat crates.io as authoritative for ownership).

### Relevance to `developing-today/code`, `id`, `fleet`, and Android

- Moving `mimalloc` from `0.1.x` to `3` consolidates upstream C fixes (`#1547`, `#1550`, slice-purge fix) and Rust bindings under Microsoft's release pipeline, removing third-party maintenance lag.
- On Linux `musl` targets used in `fleet` and static CLI tooling, `#1550` directly improves stability, while `mi_malloc_reserve` helps buffer-heavy workloads avoid full copy-reallocs.
- For **Android 16 KB page-size** builds, verify `Arena::min_alignment()` and slab/purge behavior against runtime `sysconf(_SC_PAGESIZE)` before enabling custom arenas in `id` Android native libraries.

## 2. Zig `master` Dec 2026 (`#37912` and Related Merges)

Verified from [ziglang/zig commits (Dec 6, 2026)](https://github.com/ziglang/zig/commits?after=18ce961fca33704095d3d09ddbc34703164812d0+34) and [Zig Weekly #6 (Dec 13, 2026)](https://buttondown.com/zigweekly/archive/zig-weekly-6/):

- **Removal of bundled `aro`, `translate-c`, and `resinator` (`#37912`, merged):**
  - Commits `a251410` (delete all `aro` files), `f411619` (delete `translate-c` subcommand and build step), `3a10ee2` (remove remaining `translate-c` files), `711f4aa` (remove `resinator` subcommand), `81b8a26` / `fb37ea5` (delete `resinator` files and frontend logic), and `9cc2800` (remove C translation portion of `glibc_runtime_check`).
  - C header translation now lives strictly in the external `translate-c` package rather than being shipped inside the core compiler repository.
- **Other high-impact Dec 2026 Zig `master` merges and accepted proposals:**
  - `#37435` (merged): package conflict resolution in the build system (selection, namespacing, or exemption) and replacing `zig std` with `zig doc`.
  - `#37909` (merged): deletes the managed `std` hash map API and removes default field values in favor of the empty declaration.
  - `#37954` (merged): defaults ICF (`--icf`) to on in non-debug optimizations; lets `zig cc` pass `--icf=none|safe|all` to `lld`.
  - `#37976` (merged): `std.crypto.pcurves` faster P-384 and reported `~8x–12x` faster field inversion across prime-order curves (vendor/author claim from PR summary; benchmark locally before citing for SLA decisions).
  - `#37984` (merged): fixes Windows directory traversal in `std.{tar,zip}` via backslashes or drive letters (`..\foo`, `C:foo`).
  - `#37858` (accepted with amendments): adds `@speculativeLoad`, `@speculativeLoadSentinel` (arrays only), and `@freeze` for safe bounds-bounded SIMD sentinel search.
  - `#37413` (accepted): runtime-known index vector for `@shuffle` (motivated by lookup tables and PQ rejection sampling).

### Relevance to Roc Platforms, C ABI Boundaries, and Nix CI

- Any **Roc platform** or C-interop build using `zig translate-c` or `zig rc`/`resinator` must decouple from compiler-bundled tooling and pin the external `translate-c` package (and Windows resource tool where needed) in its Nix/Zig build graph.
- Defaulting ICF on in non-debug builds (`#37954`) can shrink final binaries, but code relying on unique function pointer identities across C ABI / DLL plugin boundaries should explicitly verify whether `--icf=safe` or `--icf=none` is required.
- `#37984` is worth tracking as a Windows supply-chain/archive-extraction hardening baseline in any Zig-based fetchers or unpackers.

## 3. Newly Queued / Follow-Up Items

- **`motiejus/zig1.c` (starter queue):** Zig interpreter written in C capable of bootstrapping Zig `0.17.1` using only a C compiler (reported in Zig Weekly #6; evaluate reproducibility/supply-chain bootstrap value and LLM-authorship audit requirements).
- **`ZeBridge` (cross-lane pointer for Lane 2):** Bidirectional local-first sync engine between Postgres and edge clients over NATS (from Ziggit Dec 2026 thread).
- **Actionable design/impl candidates (no new GitHub issues filed — read-only environment):**
  1. Audit `developing-today/code` workspaces for `mimalloc` `0.1.x` pins and evaluate upgrading to first-party `mimalloc = "3"` (`v3.7.3`) with `secure_basic` benchmarked against default and `tikv-jemallocator`.
  2. Audit Roc platform / Zig build scripts for `zig translate-c`, `resinator`, managed `std.HashMap`, and function-pointer identity assumptions under `--icf`.

## 4. Facts vs. Claims vs. Gaps

- **Verified facts:** Release versions, dates, PR/issue numbers, commit hashes, and breaking API signatures cited directly from GitHub (`microsoft/mimalloc`, `ziglang/zig`), `crates.io/crates/mimalloc`, and Zig Weekly #6.
- **Third-party / author claims:** `~8x–12x` `std.crypto.pcurves` inversion speedup (`#37976`), `~5–10%` `secure` overhead (XERJ guide), and `100.2M` crates.io download count (XERJ snapshot, Dec 26, 2026).
- **Gaps:** No local `cargo build`/`zig build` benchmark was run (`compiled_by_producer: false`); `mi_malloc_reserve` behavior on Android 16 KB page-size kernels remains unmeasured in this run.
