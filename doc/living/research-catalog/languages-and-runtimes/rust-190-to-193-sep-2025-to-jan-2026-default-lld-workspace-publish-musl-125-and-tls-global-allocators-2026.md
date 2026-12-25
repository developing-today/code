---
slug: rust-190-to-193-sep-2025-to-jan-2026-default-lld-workspace-publish-musl-125-and-tls-global-allocators-2026
title: "Rust 1.90–1.93 (Sep 2025 – Jan 2026): Default rust-lld Linker on Linux x86_64, Native Cargo Workspace Publish, Bundled musl 1.2.5 DNS Fix & TLS-Safe Global Allocators"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - rust-193-musl-125-static-binaries-and-lld-ci-profile-for-fleet.md
  - android-16kb-elf-page-size-enforcement-and-rust-so-release-profiles-2025-2026.md
---

# `Rust 1.90`–`1.93` (Sep 2025 – Jan 2026): Default `rust-lld` Linker on Linux `x86_64`, Native Cargo Workspace Publish, Bundled `musl 1.2.5` DNS Fix & TLS-Safe Global Allocators

## Summary

Between **`Rust 1.90.0`** (Sep 18, 2025) and **`Rust 1.93.0`** (Jan 22, 2026), the Rust toolchain delivered three high-leverage systems-engineering upgrades: (1) **`rust-lld`** became the **default linker on `x86_64-unknown-linux-gnu`** (cutting link times without manual `.cargo/config.toml` hacks), (2) Cargo gained **native multi-crate workspace publishing** (`cargo publish --workspace`), and (3) `*-linux-musl` targets upgraded to **bundled `musl 1.2.5`** (fixing large-DNS-record / recursive-resolver bugs in static Linux binaries) alongside **re-entrancy-safe `thread_local!` inside custom `#[global_allocator]`s** and per-line `cfg` attributes in `asm!`.

## Architecture & Evolution

- **Default `rust-lld` & Workspace Publish (`Rust 1.90.0`, Sep 18, 2025)**:
  - `x86_64-unknown-linux-gnu` now links via bundled `rust-lld` out of the box (opt-out via `rustflags = ["-Clinker-features=-lld"]`).
  - Native workspace publishing verifies the entire dependency-ordered crate set as if published (including `--dry-run`), though publishes remain non-atomic if a network error interrupts mid-batch.
- **Bundled `musl 1.2.5` & Systems Ergonomics (`Rust 1.93.0`, Jan 22, 2026)**:
  - Upgraded `x86_64`, `aarch64`, and `powerpc64le` `*-linux-musl` targets from `musl 1.2.3` to **`1.2.5`**, bringing critical TCP/large-record DNS resolver fixes for static container/edge binaries.
  - **Breaking Compatibility Note**: `musl 1.2.4+` removed legacy compatibility symbols—workspaces must ensure `libc >= 0.2.146`.
  - **TLS-Safe Global Allocators**: Standard library internals now allow custom Rust `#[global_allocator]` implementations to call `thread_local!` and `std::thread::current` safely without infinite allocator re-entrancy (routing TLS init via the system allocator).
  - Stabilized `Vec::into_raw_parts`, `String::into_raw_parts`, `<[T]>::as_array`, `Duration::from_nanos_u128`, `std::fmt::from_fn`, and per-line `#[cfg(...)]` inside `asm!`.

## Design Trade-Offs & Failure Modes

- **`musl` Allocator Contention Under Heavy Multithreading**: While `musl 1.2.5` fixes DNS, musl's default `mallocng` allocator can still lag glibc/`mimalloc`/`jemalloc` on multi-core workloads—pair `*-linux-musl` static binaries with `mimalloc` or `tikv-jemallocator` (now even easier with `1.93` TLS-safe allocators).
- **Non-Atomic Workspace Publishes**: Always run `cargo publish --workspace --dry-run` in CI before releasing multi-crate workspaces.

## Cross-Platform, Wasm & Android Implications

- Faster `x86_64` Linux `rust-lld` builds speed up Nix/CI iteration for `id`, `Super`, `Fleet`, and `Launchpad`, while `musl 1.2.5` makes scratch-container/Talos static binaries DNS-reliable.

## Concrete Relevance to `developing-today/code`

- **CI & Static Deployment**: Standardize **[`Rust 1.93+` (`musl 1.2.5` + `rust-lld` + `mimalloc`) static binary & CI profiles for `Fleet` & `Launchpad`](rust-193-musl-125-static-binaries-and-lld-ci-profile-for-fleet.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Rust 1.90.0` (Sep 18, 2025; default `rust-lld` on `x86_64-unknown-linux-gnu`, `-Clinker-features=-lld` opt-out, native Cargo workspace publish) and `Rust 1.93.0` (Jan 22, 2026; bundled `musl 1.2.5` DNS improvements & `libc >= 0.2.146` requirement, TLS-safe global allocators, `cfg` on `asm!` lines, stabilized APIs) are verified directly from `blog.rust-lang.org`.

## Primary Citations

- [Rust Official Blog — Announcing `Rust 1.90.0` (Default `LLD` & Workspace Publishing, Sep 18, 2025)](https://blog.rust-lang.org/2025/09/18/Rust-1.90.0/)
- [Rust Official Blog — Faster Linking Times with `1.90.0` Stable on Linux Using `LLD` (Sep 1, 2025)](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/)
- [Rust Official Blog — Announcing `Rust 1.93.0` (`musl 1.2.5`, TLS Global Allocators, `asm!` `cfg`, Jan 22, 2026)](https://blog.rust-lang.org/2026/01/22/Rust-1.93.0/)
