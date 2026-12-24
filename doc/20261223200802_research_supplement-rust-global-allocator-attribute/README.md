# Rust Reference: The `#[global_allocator]` Attribute

- **Track / Cells**: Track D (`D793-D795`)
- **Batch**: `21513-b599` (`code-producer-seat`, backfill of released `21513-b598`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [The Rust Reference -- The global_allocator attribute](https://doc.rust-lang.org/reference/runtime.html#the-global_allocator-attribute)

## 1. Purpose and Scope

In Rust, heap-backed collections (`Box`, `Vec`, `String`, `Arc`, `BTreeMap` in `alloc`/`std`) obtain and release memory through a single process-wide **global allocator**. By default, `std` configures the platform's system allocator (`std::alloc::System`). Applying the `#[global_allocator]` attribute to a `static` item overrides this default with a custom allocator (such as `jemalloc`, `mimalloc`, `bumpalo`/arena wrappers, profiling/counting allocators, or embedded heap managers in `#![no_std]` + `alloc` targets).

## 2. Syntactic and Linkage Rules

```rust
use std::alloc::{GlobalAlloc, Layout, System};

#[global_allocator]
static ALLOC: System = System;
```

Strict compiler and linker constraints:

1. **Static item only**: `#[global_allocator]` may only be applied to a non-`mut` `static` item whose type implements `core::alloc::GlobalAlloc` (which requires `Sync` because the global allocator is shared concurrently across all threads).
2. **At most one per dependency graph**: Every final binary, `dylib`, `cdylib`, or `staticlib` may contain at most one `#[global_allocator]`. Defining two produces a compile/link error (`the #[global_allocator] in this crate conflicts with global allocator in ...`).
3. **`#![no_std]` + `alloc` requirement**: When linking `extern crate alloc;` without `std`, the final artifact **must** provide a `#[global_allocator]` (otherwise linking fails with missing `__rust_alloc` / `__rust_dealloc` symbols).
4. **Library crate hygiene**: Reusable library crates must **not** declare a `#[global_allocator]`; doing so breaks any downstream binary that chooses its own allocator or depends on another crate doing the same.

## 3. Safety Invariants and Pitfalls of Custom `GlobalAlloc` Implementations

- **No unwinding across `GlobalAlloc` methods**: Unwinding out of `alloc`, `dealloc`, `alloc_zeroed`, or `realloc` is undefined behavior; custom allocators must never panic on failure (return `core::ptr::null_mut()` instead so `alloc::handle_alloc_error` is invoked).
- **Re-entrancy hazard**: A custom `#[global_allocator]` must not transitively call back into the global allocator (for example, calling `println!`, `format!`, or `Vec::push` inside `alloc()`) without an explicit re-entrancy guard, or it will trigger infinite recursion / stack overflow or deadlock on a non-reentrant mutex.
- **Zero-sized layouts**: Callers of `GlobalAlloc::alloc` must not pass a `Layout` with `size == 0` (which is UB on `GlobalAlloc`); standard containers handle ZSTs without invoking the global allocator.
- **Alignment and pointer provenance**: Returned pointers must satisfy `layout.align()` and remain valid for `layout.size()` bytes until passed to `dealloc`/`realloc` with the exact same `Layout`.

## 4. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary Rust Reference URL resolves (`https://doc.rust-lang.org/reference/runtime.html#the-global_allocator-attribute`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
