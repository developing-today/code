# Research Supplement: `rustc` `--remap-path-scope` & Cargo `trim-paths` (RFC 3127)

- **Batch**: `21513-b133` (`code-producer-seat`)
- **Track / Cells**: Track I (`I172`-`I174`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes fine-grained source path sanitization in `rustc` and Cargo from [RFC 3127: `trim-paths`](https://rust-lang.github.io/rfcs/3127-trim-paths.html), [rust-lang/rust Tracking Issue #111540](https://github.com/rust-lang/rust/issues/111540), [The Cargo Book: Profiles](https://doc.rust-lang.org/beta/cargo/reference/profiles.html), and [Rust Release Notes](https://doc.rust-lang.org/releases.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `--remap-path-scope` Scopes & `object` Shorthand

- **Granular Control Over `--remap-path-prefix`**: Previously, `--remap-path-prefix` remapped paths uniformly across diagnostics, embedded macros, and debuginfo, which broke local debugger source lookup when debuginfo lived in separate files. RFC 3127 introduces `--remap-path-scope` (stabilized in `rustc`), accepting a comma-separated list of scopes:
  - `macro`: remaps paths expanded by `std::file!()` (which populate embedded panic messages).
  - `diagnostics`: remaps paths printed in compiler diagnostic messages.
  - `unsplit-debuginfo`: remaps debuginfo embedded directly in compiled executables or libraries.
  - `split-debuginfo`: remaps debuginfo written into separate split debuginfo files (e.g., `.dwp`/`.dwo`/`.dSYM`).
  - `split-debuginfo-path`: remaps the path embedded inside the binary that points to separate split debuginfo files (such as `.pdb`, `.dwo`, or `.o` paths).
  - `object`: shorthand alias for `macro,unsplit-debuginfo,split-debuginfo-path` -- sanitizing all paths embedded inside distributed binaries while keeping local diagnostics and separate split debuginfo files usable for crash symbolication.
  - `all` / `true`: preserves legacy `--remap-path-prefix` behavior across all scopes.

### 2.2 Cargo `trim-paths`, Precedence & Linker Limitations

- **Cargo Profile Integration**: Cargo's `profile.<name>.trim-paths` option defaults to `"none"` in `dev` and `release` profiles and provides a simplified wrapper over `--remap-path-scope`. User-supplied `--remap-path-prefix` flags via `RUSTFLAGS` take precedence over Cargo's generated mappings when passed after Cargo's arguments.
- **Macro & Linker Edge Cases**: Remapping affects `file!()` and `include!()` paths (which can break runtime code inspecting its own source path via `file!()`). Additionally, external linkers can still embed absolute paths that `rustc` cannot remap -- for example, macOS linkers emit OSO entries referencing object files, and MSVC `link.exe` embeds `.pdb` paths. On macOS, combining `debug = true`, `trim-paths = "object"`, `split-debuginfo = "packed"`, and `strip = "debuginfo"` keeps those paths out of the shipped executable while retaining a separate `.dSYM` bundle for crash symbolication.

## 3. Architecture & Operational Guardrails

| Hazard                                                         | Root Cause                                                                                                        | Guardrail                                                                                                                                                              |
| -------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Leaking builder usernames/workspace paths in release binaries  | Leaving `trim-paths = "none"` or remapping only `macro` without debuginfo paths                                   | Configure `trim-paths = "object"` (or `--remap-path-scope=object`) in release profiles so panic strings, embedded debuginfo, and split-debuginfo paths are sanitized   |
| Broken crash symbolication when distributing stripped binaries | Using `trim-paths = "all"` / broad `--remap-path-prefix` that strips paths inside separate `.dSYM`/`.dwp` bundles | Pair `trim-paths = "object"` with `split-debuginfo = "packed"` and `strip = "debuginfo"` so shipped binaries are clean while separate symbol bundles remain debuggable |
| Runtime test/tool regressions from remapped `file!()`          | Code reading fixture paths relative to `std::file!()` under `macro` scope remapping                               | Use `CARGO_MANIFEST_DIR` or explicit test-data env vars instead of `file!()` for runtime path resolution                                                               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 3127: `trim-paths` -- The Rust RFC Book](https://rust-lang.github.io/rfcs/3127-trim-paths.html)
- [Tracking Issue for `trim-paths` RFC 3127 (#111540) -- rust-lang/rust](https://github.com/rust-lang/rust/issues/111540)
- [Profiles -- The Cargo Book](https://doc.rust-lang.org/beta/cargo/reference/profiles.html)
- [Rust Release Notes -- Rust Documentation](https://doc.rust-lang.org/releases.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Leaking builder usernames/workspace paths in release binaries | Leaving `trim-paths = "none"` or remapping only `macro` without debuginfo paths | Configure `trim-paths = "object"` (or `--remap-path-scope=object`) in release profiles so panic strings, embedded debuginfo, and split-debuginfo paths are sanitized |
  | Runtime test/tool regressions from remapped `file!()` | Code reading fixture paths relative to `std::file!()` under `macro` scope remapping | Use `CARGO_MANIFEST_DIR` or explicit test-data env vars instead of `file!()` for runtime path resolution |
