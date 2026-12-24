# Research Supplement: The Rust Reference -- Preludes

- **Batch / Track / Cells**: `21513-b464` / Track D (Rust Language Reference) / `D616-D618`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _The Rust Reference_, Chapter 12.3 "Preludes" (`[names.preludes]`) and Chapter 12 "Names" (`[names]`).
  - Preludes chapter: <https://doc.rust-lang.org/reference/names/preludes.html>
  - Names overview: <https://doc.rust-lang.org/reference/names.html>

## 1. Definition and Resolution Semantics

A **prelude** in Rust is a collection of names automatically brought into scope in every module of a crate. Crucially, prelude names are **not members of the module itself**; they are implicitly queried during name resolution. Consequently, even though a type such as `Box` is in scope everywhere via the standard library prelude, it cannot be referenced via `self::Box` because `Box` is not declared inside the current module.

Because prelude lookup sits below explicit local declarations and `use` imports in name resolution, any locally defined item or import shadows the corresponding prelude name within that module.

## 2. The Five Rust Preludes

The Rust Reference defines five distinct preludes (`[names.preludes.kinds]`):

1. **Standard library prelude**:
   - Edition-versioned set of pervasive items (such as `Option`, `Result`, `Box`, `Vec`, `String`, `Copy`, `Clone`, `Send`, `Sync`, `Iterator`, `From`/`Into`, and `Drop`) automatically imported from `std` (or `core` under `#![no_std]`).
2. **Extern prelude**:
   - External crates passed to `rustc` via `--extern` (including `std`, or `core` when `#![no_std]` is applied at the crate root) are available as top-level paths without requiring `extern crate` declarations (starting in Rust 2018).
   - Writing `#![no_std]` uses MetaWord syntax, is allowed only on the crate root, and removes `std` from the extern prelude in favor of `core` (though an explicit `extern crate std;` still links `std`).
3. **Language prelude**:
   - Always in scope regardless of attributes.
   - **Type namespace**: `bool`, `char`, `str`, signed/unsigned integer types (`i8`..`i128`, `u8`..`u128`), pointer-sized integers (`isize`, `usize`), and floating-point types (`f32`, `f64`).
   - **Macro namespace**: built-in attributes and built-in derive macros.
4. **`macro_use` prelude**:
   - Macros imported from external crates via `#[macro_use] extern crate ...;`.
5. **Tool prelude**:
   - External tool names (such as `clippy` and `rustfmt`) placed in the type namespace for tool attributes (e.g., `#[clippy::...]`).

## 3. Controlling Preludes with `no_implicit_prelude`

- The `#[no_implicit_prelude]` attribute (MetaWord syntax) may be applied to the crate root (`#![no_implicit_prelude]`) or to a specific module (`#[no_implicit_prelude] mod example { ... }`) to affect that module and its descendants.
- `[names.preludes.no_implicit_prelude.excluded-preludes]`: It prevents the **standard library prelude**, **extern prelude**, **`macro_use` prelude**, and **tool prelude** from being brought into scope.
- The **language prelude** remains in scope even under `no_implicit_prelude`, so primitive types (`bool`, `u32`, `str`, etc.) and built-in attributes continue to resolve.

## 4. Specification and Design Takeaways for Spec-Gen

- **Hygiene in macro-generated code**: Code generators and proc-macros targeting arbitrary user modules (which may enable `#[no_implicit_prelude]` or shadow `Result`/`Option`/`Ok`/`Err`) should emit fully qualified paths (`::core::result::Result`, `::core::option::Option`) rather than relying on the standard library prelude.
- **Crate-root attribute invariants**: Spec-gen lints and AST validators should verify that `#![no_std]` appears at most once and only at the crate root, whereas `#[no_implicit_prelude]` is valid on both crate roots and nested modules.
- **Edition-aware trait resolution**: Because edition preludes add traits (e.g., `TryFrom`/`TryInto` in 2021, `Future`/`IntoFuture` in 2024), generated specs should record the target Rust edition when relying on prelude trait methods.

## 5. Verification Checklist (Integrator / Reviewer)

- Verify all primary-source URLs resolve cleanly.
- Confirm the five prelude categories, language prelude contents, and `no_implicit_prelude` exclusion rules against The Rust Reference.
- Confirm additive-only scope under `doc/20261220231504_research_supplement-rust-preludes/README.md`.
