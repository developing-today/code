# Rust `1.95` → `1.100.1` (`Apr`–`Nov 2026`) Refresh: Never Type (`!`), Cargo `min-publish-age`, `extern "C"` Variadics, Algebraic FP & Parallel Frontend

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b051`)
- **Status**: `r2` (Deep Research Refresh — extends `rust-190-to-192`)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Rust `1.90`–`1.92` Default `rust-lld` Baseline](./rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md)
  - [`rustc` 2026 Compiler Speedups](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)
  - [`stabby 72` & Rust ABI-Stable Plugin Boundaries](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
  - [`faer 0.24.4` vs. OpenBLAS Pure-Rust SIMD](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
  - [Starter: Rust `1.100.1` Cargo `min-publish-age`, Unused Deps & `extern "C"` Variadics for `id` and `fleet`](./starter-rust-1100-1-cargo-publish-age-unused-deps-and-c-variadics-for-id-and-fleet-2026.md)

## 1. What Changed Since Our Rust `1.90`–`1.92` Baseline

Between April and November 2026, Rust shipped six major stable releases culminating in **`1.100.0`** (November 12, 2026) and **`1.100.1`** (November 27, 2026) ([Rust Release Announcements](https://blog.rust-lang.org/releases/), [Rust Blog](https://blog.rust-lang.org/)). Alongside headline language stabilizations—the **never type (`!`)**, **`extern "C"` variadic definitions**, and **algebraic floating-point operations**—Rust `1.100` delivered practical supply-chain and workspace hygiene features (`Cargo` publish-age cooldowns and unused-dependency warnings), while nightly enabled both the **next-generation borrow checker** (Jul/Aug 2026) and the **parallel `rustc` frontend** (Nov 16, 2026).

## 2. Release-by-Release Verified Highlights (`1.96` → `1.100.1`)

| Release               | Date         | Verified Highlights                                                                                                                                                                                                                                                                                                                                                                                                       |
| :-------------------- | :----------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`1.96.0`–`1.97.1`** | May–Jul 2026 | Fixed `ManuallyDrop<Box<_>>` post-drop move UB (RFC 3336); nightly enabled next-gen borrow checker ([Rust Blog](https://blog.rust-lang.org/)).                                                                                                                                                                                                                                                                            |
| **`1.98.0`**          | Aug 20, 2026 | **Algebraic FP methods** (`f32`/`f64::algebraic_add/sub/mul/div/rem` — `-ffast-math` reassociation & auto-vectorization without UB); **buffered integer formatting** (`format_into(&mut NumBuffer<Self>)`, matching `itoa` speed in `std`); stable guarantee on `ManuallyDrop<Box<_>>`; `str::substr_range` ([Rust 1.98.0 Blog](https://blog.rust-lang.org/2026/08/20/Rust-1.98.0/)).                                     |
| **`1.99.0`**          | Oct 1, 2026  | **Defining `extern "C"` / `"C-unwind"` variadic functions** (`...`, `VaList`, `VaArgSafe`) and naked variadics directly in Rust; **`Layout::for_value_raw`**, `mem::size_of_val_raw`, `mem::align_of_val_raw`; new guidance against round-trip unleaking `Box::leak` (prefer `Box::into_non_null` / `Box::into_raw` ahead of custom allocators) ([Rust 1.99.0 Blog](https://blog.rust-lang.org/2026/10/01/Rust-1.99.0/)). |
| **`1.100.0`**         | Nov 12, 2026 | **Never type (`!`) stabilized** after 10 years (`Infallible` becomes an alias); **Cargo `min-publish-age`** waiting period ignoring freshly published crate versions; **unused-dependency warnings**; `DropGuard`; `bool::toggle` ([CodeWorlds / Rust 1.100](https://www.codeworlds.com/en/collections/news/rust-1-100-cargo-publish-age-never-type-2026-11-12)).                                                         |
| **`1.100.1`**         | Nov 27, 2026 | Reverted an unstable `const Iterator` change from `1.100.0` that caused valid `Iterator` impls to fail trait inference ([Rust 1.100.1 Blog](https://blog.rust-lang.org/releases/latest/)).                                                                                                                                                                                                                                |

## 3. Failure Modes & Migration Traps

- **Skip `1.100.0`, Pin `1.100.1+`**: `1.100.0` had an `Iterator` trait-inference regression fixed 15 days later in `1.100.1`.
- **Algebraic FP Non-Determinism**: `algebraic_add`/`mul` never cause UB, but their exact rounding/reassociation is explicitly non-deterministic across optimization levels and targets—**never** use them in deterministic lockstep/rollback game loops (ROC Arcade) or cryptographic/consensus code; reserve them for DSP, rendering, or ML kernels.
- **`Box::leak` Round-Trip Unleaking**: Audit FFI boundaries in `id` and `fleet` that reconstruct `Box::from_raw` from `Box::leak` and migrate to `Box::into_non_null` / `Box::into_raw` so future custom-allocator collections stay sound.

## 4. Concrete Relevance to `developing-today/code`

- **Supply-Chain Defense (`min-publish-age`)**: Enabling Cargo's `1.100` publish-age cooldown (e.g., 3–7 days) in `developing-today/code` directly blunts fast-moving crates.io account takeovers (like the `arrayref` compromise noted in our BLAKE3 `1.8.7` research) while unused-dependency warnings prune Cargo bloat.
- **Zero-Dep Formatting & FFI**: Replace `itoa` with `std`'s `format_into(&mut NumBuffer<Self>)` (`1.98+`), and use native `extern "C"` variadics (`1.99+`) wherever C host/DLL shims require variadic callbacks.
