# Research Supplement: `rustc` `--remap-path-prefix` & `--remap-path-scope`

- **Batch**: `21513-b153` (`code-producer-seat`)
- **Track / Cells**: Track I (`I199`-`I201`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The rustc Book: Remap source paths](https://doc.rust-lang.org/rustc/remap-source-paths.html) and [Rust RFC 3127 (`trim-paths`)](https://rust-lang.github.io/rfcs/3127-trim-paths.html), covering `--remap-path-prefix` matching rules, `--remap-path-scope` granularity, `.rmeta`/`.rlib` metadata behavior, and platform linker caveats for reproducible builds.

## 2. `--remap-path-prefix` Syntax and Precedence (`I199`)

- **Form**: `--remap-path-prefix FROM=TO` rewrites any emitted path prefix equal to `FROM` into `TO`. `FROM` may contain `=`, while `TO` may not.
- **Strictly textual**: Replacement performs raw string prefix matching with no awareness of platform path separators (`/` vs `\`), which requires careful quoting and dual-separator awareness on Windows.
- **Last-match-wins**: When multiple `--remap-path-prefix` flags match the same path, the **last** matching mapping wins. Consequently, user-supplied `RUSTFLAGS` mappings placed after Cargo's own remappings override Cargo defaults.
- **Relative vs absolute inputs**: Cargo often invokes `rustc` with relative paths (e.g., `src/main.rs`), while debuginfo or `#[path = "..."]` may still emit absolute paths; consistent normalization requires remapping both relative and absolute prefixes.

## 3. `--remap-path-scope` and `.rmeta`/`.rlib` Metadata Impact (`I200`)

`--remap-path-scope` controls where `--remap-path-prefix` applies (comma-separated or repeated flags, aggregated):

- `macro`: Remaps `std::file!()` expansions (which feed embedded panic messages).
- `diagnostics`: Remaps compiler error/warning paths printed to console.
- `debuginfo` / `coverage`: Remaps debug and coverage metadata.
- `object`: Alias for `macro,coverage,debuginfo` -- sanitizes paths in compiled executables and libraries without rewriting console diagnostics.
- `all` (default when `--remap-path-scope` is omitted): Applies to all scopes (including unstable scopes) and makes a best-effort pass on `rustc` crate metadata.
- **Metadata retention hazard**: Narrower scopes (including `object`) do **not** remap `rustc`-generated metadata inside `.rmeta`, `.rlib`, `dylib`, or `proc-macro` artifacts because local paths are used for compiler correctness. Reproducible library builds that must scrub metadata paths must use `all` (or omit `--remap-path-scope`).

## 4. Linker and External Tool Caveats (`I201`)

`--remap-path-prefix` only covers paths emitted by `rustc` itself:

- **Windows MSVC**: The linker can independently embed absolute host paths and compiler arguments into `.pdb` files.
- **Apple / macOS**: The linker emits `OSO` debug entries that `rustc` does not remap and must be normalized with `-oso_prefix`.
- **Build scripts and external tools**: Generated Rust files emitted by `build.rs` or environment variables baked via `env!()` / `include_str!()` can still leak un-remapped host paths unless sanitized separately.

## 5. Actionable Engineering & Lint Takeaways

1. **Use `--remap-path-scope=all` (or omit `--remap-path-scope`) for reproducible `.rlib`/`.rmeta` artifacts**: Avoid relying on `object` scope alone when shipping intermediate libraries.
2. **Remap both `$CARGO_HOME` and workspace root paths, and pair with linker flags on macOS/Windows**: Eliminate host-username leakage in panic strings and debug symbols.
3. **Audit `build.rs` outputs and `file!()` runtime assumptions**: Code that opens its own source file via `file!()` at runtime will break if `macro` scope is remapped to a virtual prefix.

## 6. References

- [The rustc Book: Remap source paths](https://doc.rust-lang.org/rustc/remap-source-paths.html)
- [Rust RFC 3127: trim-paths](https://rust-lang.github.io/rfcs/3127-trim-paths.html)
