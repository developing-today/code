# Research Supplement: Cargo `[lints]` & `[workspace.lints]` Manifest Inheritance & `priority` (RFC 3389)

- **Batch**: `21513-b135` (`code-producer-seat`)
- **Track / Cells**: Track I (`I175`-`I177`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes manifest-level lint configuration, tool namespacing, signed `priority` precedence, and workspace inheritance constraints from [RFC 3389: Manifest Lints (`3389-manifest-lint`)](https://rust-lang.github.io/rfcs/3389-manifest-lint.html) and [rust-lang/cargo Issue #13157](https://github.com/rust-lang/cargo/issues/13157).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Tool-Namespaced `[lints.<tool>]` & Signed `priority` Precedence

- **Declarative Tool Mapping**: `[lints.<tool>]` centralizes lint levels in `Cargo.toml` rather than scattering `#![...]` attributes or brittle `RUSTFLAGS`. The table name corresponds to the prefix before `::` (or `rust` if none): `rust` maps to `rustc`, `clippy` to `rustc` under the Clippy driver, and `rustdoc` to `rustdoc`. Shorthand `unsafe_code = "forbid"` expands to `{ level = "forbid", priority = 0 }`.
- **Ordering Lint Groups via `priority`**: Because `rustc` evaluates command-line `-A`/`-W`/`-D`/`-F` flags left-to-right (last flag wins) and TOML tables are unordered, RFC 3389 uses a signed integer `priority` field. **Lower (e.g., negative) priority values are emitted first** and are overridden by higher priority values. Setting a lint group such as `clippy::pedantic` to `priority = -1` lets individual lint overrides at default `priority = 0` win deterministically.
- **Dependency Isolation**: Non-local dependencies remain unaffected because Cargo passes `--cap-lints` for external crates.

### 2.2 All-or-Nothing `[workspace.lints]` Inheritance

- **No Per-Crate TOML Mixing**: Workspaces define shared rules under `[workspace.lints.<tool>]`, and member crates opt in with `[lints] workspace = true`. By design in RFC 3389, mixing `workspace = true` with additional `[lints.*]` keys in a member's `Cargo.toml` is a **hard error** (`cannot override workspace.lints in lints`).
- **Override Patterns**: When a single member crate must relax a workspace lint (e.g., allowing `unsafe_code` in a low-level FFI crate), either (1) place `#![allow(...)]` in the crate root (`lib.rs`/`main.rs`), which overrides Cargo's CLI `-W`/`-D` flags (note: `forbid` cannot be overridden by `allow`), or (2) omit `workspace = true` in that member and specify its full `[lints]` table explicitly.

## 3. Architecture & Operational Guardrails

| Hazard                                                           | Root Cause                                                                                       | Guardrail                                                                                                                                                                 |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Individual lint override silently ignored by a lint group        | Leaving a lint group (e.g., `all`, `pedantic`) and an individual lint at the same `priority = 0` | Assign negative `priority` (e.g., `priority = -1`) to lint groups so individual `priority = 0` overrides always emit later on the compiler command line                   |
| Build failure when customizing one crate's lints in a workspace  | Mixing `workspace = true` with extra keys under `[lints]` in a member `Cargo.toml`               | Keep `workspace = true` clean and apply crate-specific relaxations via crate-root `#![allow(...)]` (avoiding `forbid` at workspace level if any crate needs an exception) |
| Inconsistent lints across `cargo check`, `clippy`, and `rustdoc` | Duplicating crate attributes or ad-hoc `RUSTFLAGS` per CI job                                    | Consolidate shared policies in `[workspace.lints.rust]`, `[workspace.lints.clippy]`, and `[workspace.lints.rustdoc]`                                                      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 3389: Manifest Lints (`3389-manifest-lint`) -- The Rust RFC Book](https://rust-lang.github.io/rfcs/3389-manifest-lint.html)
- [Packages overriding inherited lints in `Cargo.toml` (#13157) -- rust-lang/cargo](https://github.com/rust-lang/cargo/issues/13157)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Individual lint override silently ignored by a lint group | Leaving a lint group (e.g., `all`, `pedantic`) and an individual lint at the same `priority = 0` | Assign negative `priority` (e.g., `priority = -1`) to lint groups so individual `priority = 0` overrides always emit later on the compiler command line |
  | Build failure when customizing one crate's lints in a workspace | Mixing `workspace = true` with extra keys under `[lints]` in a member `Cargo.toml` | Keep `workspace = true` clean and apply crate-specific relaxations via crate-root `#![allow(...)]` (avoiding `forbid` at workspace level if any crate needs an exception) |
  | Inconsistent lints across `cargo check`, `clippy`, and `rustdoc` | Duplicating crate attributes or ad-hoc `RUSTFLAGS` per CI job | Consolidate shared policies in `[workspace.lints.rust]`, `[workspace.lints.clippy]`, and `[workspace.lints.rustdoc]` |
