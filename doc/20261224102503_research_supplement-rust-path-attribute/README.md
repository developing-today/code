# Rust `#[path]` Attribute: Explicit Module Source File Resolution

- **Batch / Cell**: `21513-b627` / Track D (`D829-D831`)
- **Primary Source**: [The Rust Reference -- Modules (`path` attribute)](https://doc.rust-lang.org/reference/items/modules.html)
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Overview and Default Resolution

By default, an out-of-line Rust module declaration `mod foo;` resolves to either `foo.rs` or `foo/mod.rs` relative to the directory of the declaring module. The built-in `#[path = "..."]` attribute overrides this default mapping, decoupling the logical Rust module tree from the physical directory layout on disk.

```rust
#[path = "foo.rs"]
mod bar;

#[path = "jobs/jobs.rs"]
mod jobs;
```

In the second example, a codebase can place module root files in subdirectories without using `mod.rs` filenames.

## 2. Path Resolution Rules

The Rust Reference defines distinct relative-path resolution rules depending on whether `#[path]` is placed on a non-inline module (`mod name;`) or an inline module (`mod name { ... }`):

| Declaration Form                          | Resolution Behavior                                                                                                                        |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Non-inline `#[path = "x.rs"] mod a;`      | Loads `x.rs` relative to the directory of the current source file; child modules inside `a` resolve relative to `x.rs`'s parent directory. |
| Inline `#[path = "dir"] mod a { mod b; }` | Sets the base directory for child out-of-line modules (`b` resolves to `dir/b.rs` or `dir/b/mod.rs`) relative to the current directory.    |
| Nested inline `#[path]` modules           | Each nested `#[path]` appends to the enclosing module's resolved directory path.                                                           |
| Platform path separators                  | Forward slashes (`/`) are portable across Unix and Windows targets in `#[path]` string literals.                                           |

## 3. Conditional Compilation Patterns

`#[path]` pairs cleanly with `#[cfg(...)]` to select platform-specific or feature-specific implementations under a single logical module name without extra wrapper modules:

```rust
#[cfg(unix)]
#[path = "sys/unix.rs"]
mod sys;

#[cfg(windows)]
#[path = "sys/windows.rs"]
mod sys;
```

## 4. Operational Caveats and Audit Checks

1. **Duplicate Inclusion Pitfall**: Pointing two distinct `mod` declarations to the same `.rs` file via `#[path]` compiles the file twice as two separate modules with distinct types, statics, and `TypeId` values. Prefer `pub use` re-exports instead of aliasing via `#[path]`.
2. **Build System and IDE Tracking**: Cargo and `rustc` emit dep-info entries for `#[path]`-resolved files so incremental rebuilds remain sound, but external linters or custom scripts that walk `src/` assuming 1-to-1 module naming must parse `#[path]` attributes explicitly.
3. **Diagnostic Clarity**: Keep `#[path]` targets within the crate's source directory tree rather than traversing `../` across workspace boundaries, which complicates packaging (`cargo package`) and auditability.

## 5. References

- [The Rust Reference -- Modules](https://doc.rust-lang.org/reference/items/modules.html)
