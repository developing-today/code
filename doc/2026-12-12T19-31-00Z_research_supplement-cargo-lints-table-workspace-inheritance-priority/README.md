# Track I Supplement (I97-I99): Cargo [lints] Table, Workspace Inheritance & Priority Ordering

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, Packaging & Cargo Tooling) -- `I97`, `I98`, `I99`
- **Created**: 2026-12-12T19:31:00Z

## 1. Scope & Motivation

Prior to Rust 1.74 (RFC 3389), enforcing consistent `rustc`, `clippy`, and
`rustdoc` lint policies across a multi-crate workspace required duplicating
crate-root `#![warn(...)]` attributes or passing fragile `RUSTFLAGS` strings
that invalidated build caches. Cargo's `[lints]` and `[workspace.lints]`
tables centralize lint levels declaratively in `Cargo.toml` with explicit
precedence via `priority`.

## 2. Table Structure, Levels & `priority` Ordering (`I97`)

| Tool Table            | Example Entry                                  | Underlying Driver                          |
| --------------------- | ---------------------------------------------- | ------------------------------------------ |
| **`[lints.rust]`**    | `unsafe_code = "forbid"`                       | `rustc` (lints without a `::` tool prefix) |
| **`[lints.clippy]`**  | `pedantic = { level = "warn", priority = -1 }` | `clippy-driver` (`clippy::*`)              |
| **`[lints.rustdoc]`** | `broken_intra_doc_links = "deny"`              | `rustdoc` (`rustdoc::*`)                   |
| **`[lints.cargo]`**   | `unused_dependencies = "warn"`                 | Cargo internal manifest lints              |

- **Levels**: Each lint maps to `allow`, `warn`, `deny`, or `forbid`. Shorthand
  `foo = "warn"` expands to `{ level = "warn", priority = 0 }`.
- **`priority` Precedence Rules**: `priority` is a signed integer controlling
  command-line flag emission order. **Lower (typically negative) priority
  values are emitted first and overridden by higher priority values** -- so
  enabling a broad group like `pedantic = { level = "warn", priority = -1 }`
  lets individual overrides at default `priority = 0` (e.g.,
  `module_name_repetitions = "allow"`) cleanly override the group.

## 3. Workspace Inheritance & All-or-Nothing Constraint (`I98`)

- **Defining & Inheriting**: Define shared rules under `[workspace.lints.*]`
  in the root `Cargo.toml`, and opt member crates in with:
  ```toml
  [lints]
  workspace = true
  ```
- **No Per-Crate TOML Overrides Yet**: Per RFC 3389, mixing
  `workspace = true` with additional lint entries in a member's `[lints]` table
  is a hard error. Member crates that need a narrow exception (such as allowing
  `unsafe_code` in one FFI crate or `unwrap_used` inside `#[cfg(test)]`) must
  either omit `workspace = true` or apply targeted `#[allow(...)]` attributes
  in source (noting that `forbid` cannot be overridden by `allow`).

## 4. Operational Best Practices (`I99`)

- **Avoid `forbid` on Lints Tests Need to Relax**: Because `[lints]` applies
  uniformly to library code, binaries, tests, benchmarks, and examples, reserve
  `forbid` for true invariants (like `unsafe_code` in pure-safe crates) and use
  `deny` or `warn` for rules that test modules legitimately relax via
  `#[allow(...)]`.
- **Always Assign Negative Priority to Lint Groups**: Set `priority = -1` on
  any lint group (`all`, `pedantic`, `nursery`) in `[workspace.lints.clippy]`
  so Cargo never rejects individual lint overrides as ambiguous.

## 5. Primary References

- The Cargo Book -- The Manifest Format (`[lints]` section):
  https://doc.rust-lang.org/cargo/reference/manifest.html
- Rust RFC 3389 -- Manifest Lint Configuration (`[lints]` and `[workspace.lints]`):
  https://rust-lang.github.io/rfcs/3389-manifest-lint.html
