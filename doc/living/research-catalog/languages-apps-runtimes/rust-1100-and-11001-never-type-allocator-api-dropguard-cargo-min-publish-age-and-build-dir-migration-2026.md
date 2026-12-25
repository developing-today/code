# Rust `1.100.0` & `1.100.1` (Nov 2026): Never Type (`!`), Core `Allocator` API, `DropGuard`, Cargo `min-publish-age`, and `build-dir` Migration Audit

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`lane3-b079`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `developing-today/code` Rust workspace (`id`, `fleet`, `super`, `launchpad`), Nix/CI build scripts, supply-chain hardening, and custom allocator / FFI ergonomics
- **Related catalog notes**:
  - [Layered Rust Supply-Chain CI: `cargo-deny` `0.22.3`, Selective `cargo-vet`, and `cargo-auditable` for `developing-today/code` (2026)](./layered-rust-supply-chain-ci-cargo-deny-0223-selective-cargo-vet-and-cargo-auditable-for-developing-today-code-2026.md)
  - [`cargo-deny` `0.21` to `0.22.3` and `cargo-vet` (2026): Rust Supply-Chain Expiry Waivers, Audit Feed Lag, and Safe I/O Limits](./cargo-deny-021-to-0223-and-cargo-vet-2026-rust-supply-chain-expiry-waivers-audit-feed-lag-and-safe-io-limits-2026.md)
  - [`mimalloc` `v3.7.2` (Nov 2026): `theap` Exit Fixes, `MI_` Env Prefix, and Swift/C23 ABI Refresh](./mimalloc-v372-nov-2026-theap-exit-fixes-mi-env-prefix-and-swift-c23-abi-2026-refresh.md)
  - [`cargo-nextest` `0.9.152`: Process Isolation, Record/Replay, Perfetto, and `RUSTSEC-2026-0412`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
  - [`cargo-semver-checks` `v0.52` (2025–2026): Trustfall, `rustdoc` JSON Type Lints, and Cargo Merge](./cargo-semver-checks-v052-2025-2026-trustfall-rustdoc-json-type-lints-and-cargo-merge-2026.md)

## Executive Summary

**Rust `1.100.0`** (released **November 12, 2026**) — followed quickly by patch release **`1.100.1`** (**November 27, 2026**, fixing an iterator-recognition regression) — is one of the highest-impact toolchain milestones in Rust's history ([Announcing Rust 1.100.0](https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/); [InfoQ](https://www.infoq.com/news/2026/11/rust-1-100-never-types/); [NiharDaily Upgrade Guide, Dec 10, 2026](https://nihardaily.com/posts/upgrading-to-rust-1100-fix-the-e0277-never-type-error)). Beyond landing ten-year language features (**Never Type `!`** and the core **`std::alloc::Allocator` API**), `1.100` changes **default compiler fallbacks, Cargo `build-dir` layouts, unused-dependency lints, and supply-chain cooldowns** that directly affect `developing-today/code`'s CI, Nix derivations, and workspace upgrades:

1. **Pin `1.100.1+`, not `1.100.0`**: `1.100.1` resolves a regression in `1.100.0` where certain types were no longer recognized as iterators ([NiharDaily](https://nihardaily.com/posts/upgrading-to-rust-1100-fix-the-e0277-never-type-error)).
2. **Audit Four Immediate Upgrade Hazards**: (a) Editions `2015`/`2018`/`2021` never-type fallback changes from `()` to `!` (`error[E0277]: !: Default is not satisfied` on ignored generic `?` calls); (b) removed `box` patterns even inside `#[cfg(...)]`-disabled code; (c) Cargo's new `build-dir` hash layout (`cargo#17287`) moving config hashes from filenames into parent directories; and (d) `[lints.cargo]` `unused_dependencies` warnings breaking `CARGO_BUILD_WARNINGS=deny` CI jobs.
3. **Adopt Native Guardrails**: Enable Cargo's `min-publish-age` (`global-min-publish-age` in `.cargo/config.toml`) alongside our `cargo-deny`/`cargo-vet` pipeline, adopt `core::mem::DropGuard` to trim `scopeguard`-style micro-crates, and leverage `std::alloc::Allocator` (`Vec::new_in` / `Box::new_in`) for targeted arena/mimalloc hot paths.

## Feature & Breaking-Change Matrix (`1.100.0` / `1.100.1`)

| Feature / Change | Technical Specification | Breaking / Failure Mode | Action for `developing-today/code` |
| --- | --- | --- | --- |
| **Never Type (`!`) Stabilization** | `!` can now be named in any type position (`Result<T, !>`, `Vec<!>`), unblocking `Infallible` = `!` after 10 years and 5 failed attempts | Editions `2015`/`2018`/`2021` change never-type fallback from `()` to `!`, triggering `E0277` (`!: Default` not satisfied) on generic `?` calls (`load()?`) and inside unupdated deps; `box` patterns removed even under `cfg` | Fix with backward-compatible turbofish (`load::<()>()?`) or explicit binding; run `cargo update -p <crate>` on failing deps; prefer `Result<T, !>` in new infallible traits |
| **Core `std::alloc::Allocator` API** | Stabilizes `Allocator` trait (`allocate`/`deallocate`/`AllocError`) and `Vec::new_in` / `Box::new_in` per-collection custom allocators (foundation of Allocators 1.0) | Narrow initial surface — many std collections/pointers still pending stabilization; not a full replacement for `#[global_allocator]` yet | Use per-collection arena or `mimalloc` allocators on targeted `id`/`fleet` hot paths without forcing process-wide allocator swaps |
| **`core::mem::DropGuard`** | Wraps `(value, closure)`, implements `Deref`/`DerefMut`, consumes value into closure on drop | None (purely additive) | Replace boilerplate RAII rollback wrappers and `scopeguard` micro-dependencies in transactional/parser paths |
| **`std::mem::conjure_zst`** | Formalizes sound vs. unsound construction of zero-sized marker tokens (e.g., PyO3 `Python<'py>` GIL proof tokens) | Prevents accidental UB from forging capability/lock ZST tokens in `unsafe` FFI code | Audit `unsafe` FFI/Android/Wasm token helpers across `id` and `roc` host bridges |
| **Cargo `[lints.cargo]` (`unused_dependencies`)** | Reports unused normal dependencies in `Cargo.toml` (skips `dev-dependencies` because not all dev targets are guaranteed built) | Breaks strict CI jobs with `CARGO_BUILD_WARNINGS=deny` | Prune dead dependencies to speed compile times; selectively allow via `[lints.cargo] unused_dependencies = "allow"` where needed |
| **Cargo `build-dir` Cache Layout (`cargo#17287`)** | Moves build-configuration hashes from filenames into parent directories, eliminating cache collisions and missed/extra rebuilds | Breaks CI/Nix/packaging scripts that hardcode glob paths under `target/debug/deps` or `target/release/deps` | Grep all Nix flakes, Android packaging scripts, and CI workflows for `target/*/deps` assumptions before bumping toolchain |
| **Cargo `min-publish-age`** | Skips crates.io versions newer than configured cooldown during `cargo update` (`global-min-publish-age` in `.cargo/config.toml`), printing held-back versions | Requires `pubtime` in registry index; **`cargo install` ignores `min-publish-age`** (pin `foo@x.y.z`); not a standalone supply-chain defense | Configure workspace cooldown (e.g., 3–7 days) + documented emergency override procedure alongside `cargo-deny` `0.22.3` and `cargo-vet` |

*Sources: [Announcing Rust 1.100.0](https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/), [NiharDaily Upgrade Guide](https://nihardaily.com/posts/upgrading-to-rust-1100-fix-the-e0277-never-type-error), [OSTechNix](https://ostechnix.com/rust-1-100-0-new-features/), [Rothy Yorn / Medium](https://medium.com/@rothyyorn9/rust-1-100-what-the-never-type-and-cargo-cooldowns-change-035e65b1ebab), [Tobias Weiss DevOps Guide](https://tobias-weiss.org/content/devops/rust-1-100-0).*

## Cross-Platform, Wasm & Android Implications

- **Android & Nix artifact discovery**: Any `cargo-ndk`, `rndk`, or Nix derivation inspecting `target/<triple>/release/deps/*.so` or `.wasm` filenames must be verified against Cargo `1.100`'s `cargo#17287` parent-directory hash layout (`cargo metadata` / `--message-format=json` remains the only stable discovery interface).
- **Wasm & Android allocator tuning**: Per-collection `Allocator` (`Vec::new_in`, `Box::new_in`) lets Wasm and Android modules isolate scratch arenas or page-aligned buffers (aligned with Android 16 KB page-size discipline) without changing the global allocator across JNI/Wasm boundaries.
- **Additional ergonomic stdlib additions**: `bool::toggle`, `Vec::from_fn`, `str::trim_prefix`, and new `PartialEq` impls comparing `Vec`/slices with `Cow` reduce allocation boilerplate across CLI and parser crates ([Medium](https://medium.com/@rothyyorn9/rust-1-100-what-the-never-type-and-cargo-cooldowns-change-035e65b1ebab); [OSTechNix](https://ostechnix.com/rust-1-100-0-new-features/)).

## Concrete Upgrade Runbook for `developing-today/code`

1. Remove any `#[allow(...)]` suppressing never-type fallback lints on the current toolchain and fix surfaced `E0277` sites using backward-compatible `::<()>()` turbofish or typed bindings.
2. Audit repository scripts, Nix derivations, and Android/Wasm packaging hooks for hardcoded `target/debug/deps` or `target/release/deps` paths (`cargo#17287`).
3. Run `cargo +1.100.1 check --all-targets` and resolve `[lints.cargo] unused_dependencies` warnings (deleting unused crates first to reclaim compile time).
4. Add `global-min-publish-age` to `.cargo/config.toml` (with a documented override flag for urgent security patches) and ensure all CI `cargo install` commands pin exact crate versions.
5. Bump `rust-toolchain.toml` / Nix Rust overlay directly to **`1.100.1+`** (skipping `1.100.0`).

## Verification & Source Classification

- **Verified facts**: Rust `1.100.0` released November 12, 2026 (`blog.rust-lang.org/2026/11/12/Rust-1.100.0/`) and `1.100.1` released November 27, 2026 (iterator regression fix); stabilizes Never Type (`!`, with Edition 2015/2018/2021 fallback change `()` -> `!`), core `Allocator` API (`Vec::new_in`, `Box::new_in`), `core::mem::DropGuard`, `std::mem::conjure_zst`, `[lints.cargo]` unused dependencies, Cargo `build-dir` hash layout (`cargo#17287`), and Cargo `min-publish-age` (requiring index `pubtime`, ignored by `cargo install`); removes `box` patterns even inside `cfg`-disabled code.
- **Unverified / gaps**: Exact per-crate breakage count inside `developing-today/code` is not measured here (requires running `cargo +1.100.1 check --all-targets` in a full toolchain environment).
- **Speculation / synthesis**: Recommended 3–7 day `global-min-publish-age` window and selective per-collection arena/`mimalloc` adoption in `id`/`fleet`.

## Primary Sources

- [The Rust Release Team — Announcing Rust `1.100.0` (November 12, 2026)](https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/)
- [InfoQ — Rust `1.100` Ships the Never Type after Ten Years and Five Failed Attempts (November 25, 2026)](https://www.infoq.com/news/2026/11/rust-1-100-never-types/)
- [NiharDaily — Upgrading to Rust `1.100`: Fix the `E0277` Never Type Error & `1.100.1` Checklist (December 10, 2026)](https://nihardaily.com/posts/upgrading-to-rust-1100-fix-the-e0277-never-type-error)
- [OSTechNix — Rust `1.100.0` Released: New Features and Cargo Improvements (November 14, 2026)](https://ostechnix.com/rust-1-100-0-new-features/)
- [Tobias Weiss — Rust `1.100.0`: `std::alloc::Allocator` & DevOps Summary (November 12, 2026)](https://tobias-weiss.org/content/devops/rust-1-100-0)
- [Rothy Yorn — Rust `1.100`: What the Never Type and Cargo Cooldowns Change (November 12, 2026)](https://medium.com/@rothyyorn9/rust-1-100-what-the-never-type-and-cargo-cooldowns-change-035e65b1ebab)
