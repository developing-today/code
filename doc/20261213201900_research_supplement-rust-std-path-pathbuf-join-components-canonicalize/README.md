# Research Supplement: Rust `std::path::Path` & `PathBuf` -- `join`, `strip_prefix` & Traversal Guardrails

- **Batch**: `21513-b125` (`code-producer-seat`)
- **Track / Cells**: Track D (`D163`-`D165`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes path-joining, Windows prefix/root handling, and component-boundary prefix stripping semantics from [Rust Standard Library: `std::path::Path`](https://doc.rust-lang.org/beta/std/path/struct.Path.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `Path::join` Absolute-Path Replacement Semantics

- **Silent Overwrite on Absolute RHS**: `Path::join<P: AsRef<Path>>(&self, path: P) -> PathBuf` creates an owned `PathBuf` by adjoining `path` to `self`. Crucially, **if `path` is absolute, it completely replaces `self`** instead of appending beneath the base directory.
- **Windows Root-Without-Prefix Edge Case**: On Windows, if `path` has a root but no drive/UNC prefix (for example, `\windows`), `join` replaces everything in `self` except `self`'s prefix (e.g., `C:\base\dir` joined with `\windows` becomes `C:\windows`), escaping the intended subdirectory.

### 2.2 Component-Aware `strip_prefix` vs String Prefix Checks

- **Component Boundaries**: `Path::strip_prefix` operates on parsed path components rather than raw bytes or characters: stripping `"/test"` or `"/test/"` from `"/test/haha/foo.txt"` yields `Ok(Path::new("haha/foo.txt"))`, avoiding classic string-prefix bugs where `"/test2/file"` falsely matches `"/test"`.
- **Lexical vs Filesystem Resolution**: `Path` operations (`join`, `strip_prefix`, `components`) are purely lexical and do not inspect the filesystem, resolve `..` segments across symlinks, or verify target existence. Containment checks against untrusted relative paths require either strict component validation (rejecting `Component::RootDir`, `Component::Prefix`, and `Component::ParentDir`) or canonicalizing both base and resolved target paths via `std::fs::canonicalize` before checking `starts_with` / `strip_prefix`.

## 3. Architecture & Operational Guardrails

| Hazard                                                                   | Root Cause                                                                                   | Guardrail                                                                                                                                              |
| ------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Directory traversal via untrusted input passed to `base.join(user_path)` | Passing an absolute path (`/etc/passwd`) or Windows rooted path (`\windows`) replaces `base` | Reject any input containing `Prefix`, `RootDir`, or `ParentDir` components before joining, or canonicalize and re-verify `starts_with(canonical_base)` |
| False containment match (`/srv/app-secret` matching `/srv/app`)          | Using `str::starts_with` instead of component-aware path methods                             | Always use `Path::starts_with` or `Path::strip_prefix` on normalized/canonical `Path` values                                                           |
| Symlink escape outside sandbox directory                                 | Performing lexical `..` cleanup without resolving on-disk symlinks                           | Resolve real filesystem paths (`fs::canonicalize` or `openat2` / `O_NOFOLLOW` strategies) before authorizing file access                               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::path::Path` -- Rust Standard Library Documentation](https://doc.rust-lang.org/beta/std/path/struct.Path.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | False containment match (`/srv/app-secret` matching `/srv/app`) | Using `str::starts_with` instead of component-aware path methods | Always use `Path::starts_with` or `Path::strip_prefix` on normalized/canonical `Path` values |
  | Symlink escape outside sandbox directory | Performing lexical `..` cleanup without resolving on-disk symlinks | Resolve real filesystem paths (`fs::canonicalize` or `openat2` / `O_NOFOLLOW` strategies) before authorizing file access |
