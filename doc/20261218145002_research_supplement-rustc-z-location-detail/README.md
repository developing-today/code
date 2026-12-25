# Research Supplement: `rustc` Unstable Flag `-Z location-detail`

- **Batch**: `21513-b351` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I463`-`I465`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book, _location-detail_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/location-detail.html

## 1. Purpose, Grammar, and Supported Values (I463)

The unstable `rustc` flag `-Z location-detail=<list>` controls which source-location components are embedded into `core::panic::Location` objects emitted for panic sites and `#[track_caller]` / `Location::caller()` call sites:

- **Default**: `-Z location-detail=file,line,column` (all three components emitted).
- **Syntax**: A comma-separated subset of `{file, line, column}` OR the literal keyword `none` (e.g., `-Z location-detail=file`, `-Z location-detail=file,line`, `-Z location-detail=none`).
- **Behavior When a Component Is Omitted**:
  - Omitting `file`: `Location::file()` returns `""` (empty string), eliminating source-file path strings from `.rodata` for panic and `#[track_caller]` sites.
  - Omitting `line`: `Location::line()` returns `0`.
  - Omitting `column`: `Location::column()` returns `0`.
- **Distinct From Debuginfo (`-C debuginfo`)**: `-Z location-detail` governs runtime `core::panic::Location` metadata compiled into the binary's read-only data, NOT DWARF/PDB debug sections (which are controlled by `-C debuginfo` and `-C strip`).

## 2. Binary-Size Optimization and Source-Path Privacy (I464)

1. **Embedded / WASM / Size-Constrained Targets (`no_std`, `wasm32`)**:
   - Every `unwrap()`, bounds check, or `#[track_caller]` site references a static `Location` descriptor; stripping `file` (or using `none` alongside `-Z build-std` and `panic = "abort"`) removes hundreds of file-path literals and reduces binary size noticeably.
2. **Build-Path Redaction and Reproducibility**:
   - While `--remap-path-prefix` rewrites absolute filesystem prefixes in embedded paths, `-Z location-detail=none` (or `line,column`) removes source filenames completely from panic payloads when binaries must not leak internal crate or module paths.
3. **Interaction With Prebuilt `std` / `core`**:
   - Passing `-Z location-detail=...` only affects crates compiled with that flag; to strip locations inside `core`/`alloc`/`std` panic helpers as well, the standard library must be rebuilt (e.g., Cargo `-Z build-std`).

## 3. Edge Cases and Spec-Gen Invariants (I465)

- **API Stability of `core::panic::Location`**: The layout and methods (`file()`, `line()`, `column()`) remain unchanged; callers must not assume `line() >= 1` or `!file().is_empty()` when `-Z location-detail` restricts fields.
- **Validation**: Unrecognized tokens in `-Z location-detail=<bad>` or combining `none` with other keys (e.g., `none,file`) MUST be rejected by `rustc` option parsing with a non-zero exit code.
- **Compiler & Test Targets**:
  1. Verify compiling with `-Z location-detail=none` makes `Location::caller().file() == ""`, `line() == 0`, and `column() == 0`.
  2. Verify `-Z location-detail=line` preserves non-zero `line()` while setting `file() == ""` and `column() == 0`.
  3. Verify `-Z location-detail=file,line,column` matches the default output.
  4. Verify invalid argument `-Z location-detail=invalid` or `-Z location-detail=none,file` fails `rustc` CLI validation.
- **Primary Source**: The Rust Unstable Book, *location-detail* -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/location-detail.html
