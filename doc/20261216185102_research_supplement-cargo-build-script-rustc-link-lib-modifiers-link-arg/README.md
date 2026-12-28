# Cargo Build Script Linker Directives: `cargo::rustc-link-lib` Modifiers (`+whole-archive`, `+bundle`, `+verbatim`), `rustc-link-search`, and Scoped `rustc-link-arg`

- **Track / Matrix Cells**: Track I (`I346`-`I348`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b263` (`offset-producer-seat`)
- **Primary Sources**:
  - The Cargo Book, Build Scripts Reference: https://doc.rust-lang.org/cargo/reference/build-scripts.html
  - `cargo_build::rustc_link_lib` Documentation (mirroring Cargo/rustc `-l` modifier syntax): https://docs.rs/cargo-build/latest/cargo_build/fn.rustc_link_lib.html
  - Rust Build Scripts Reference Summary: https://haobogu.github.io/posts/engineering/rust-build-scripts/

## 1. Instruction Prefix Evolution (`cargo::` vs. `cargo:`)

Cargo executes a package's `build.rs` script prior to compiling the crate and parses lines printed to `stdout` as structured build directives. Modern Cargo (Rust 1.77+) standardized the double-colon `cargo::` prefix (for example, `cargo::rustc-link-lib=...`, `cargo::rustc-link-search=...`, `cargo::rustc-link-arg-bins=...`) to cleanly separate built-in instructions from legacy `links` metadata key-value pairs (`cargo:KEY=VALUE`, now `cargo::metadata=KEY=VALUE`). Legacy single-colon `cargo:rustc-*` syntax remains accepted for backward compatibility, but new `-sys` crates should emit `cargo::` directives.

## 2. `cargo::rustc-link-lib` Syntax, Kinds, and Modifiers

`cargo::rustc-link-lib=[KIND[:MODIFIERS]=]NAME[:RENAME]` maps directly to `rustc`'s `-l` flag for native FFI libraries.

### Supported Library Kinds

- **`dylib`** (default): Dynamic/shared library (`.so`, `.dylib`, `.dll` import lib).
- **`static`**: Static archive (`.a`, `.lib`).
- **`framework`**: macOS/iOS Apple framework bundle.

### Linking Modifiers (`[:MODIFIERS]`)

Modifiers are comma-separated and prefixed with `+` (enable) or `-` (disable):

| Modifier        | Default          | Behavior and Use Case                                                                                                                                                                                                                                                                                                                                                                           |
| --------------- | ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `whole-archive` | `-whole-archive` | When `+whole-archive` is set on a `static` library, the linker includes every object file in the archive even if no symbol is directly referenced by Rust code. Essential for C/C++ static initializers, registration macros, or plugin tables that would otherwise be dead-stripped by the linker.                                                                                             |
| `bundle`        | `+bundle`        | Controls whether a `static` native library is packed inside the generated Rust `.rlib`. With `+bundle`, downstream crates linking the `.rlib` do not need the native `.a` on disk. With `-bundle`, the archive is not copied into the `.rlib` and is instead linked directly at final binary/cdylib link time (reducing `.rlib` bloat and avoiding duplicate archive copies across workspaces). |
| `verbatim`      | `-verbatim`      | When `+verbatim` is set, `rustc` passes `NAME` to the linker without prepending platform prefixes (`lib`) or appending extensions (`.a`, `.so`, `.lib`). Required when linking non-standard filenames such as `foo.o`, versioned `.so.1` files, or Windows libraries with custom extensions.                                                                                                    |

Example combining kind, modifiers, and rename:

```rust
println!("cargo::rustc-link-lib=static:+whole-archive,-bundle,-verbatim=mylib:renamed_lib");
```

Note that combining `-bundle,+whole-archive` when producing `.rlib` artifacts has historically required special handling because `whole-archive` semantics must survive propagation to the final link step.

## 3. `cargo::rustc-link-search` Path Kinds

`cargo::rustc-link-search=[KIND=]PATH` appends a directory to `rustc`'s `-L` search path:

- `native`: Native libraries (preferred for `-sys` crates pointing to `OUT_DIR` or system lib directories).
- `framework`: Apple framework search paths.
- `all` (default): Searches for both Rust crates and native libraries.
- `dependency` / `crate`: Rust crate search paths.

Using `native=` avoids accidentally exposing unrelated `.rlib` files in a system directory to Rust's crate resolver.

## 4. Scoped Linker Arguments (`cargo::rustc-link-arg*`)

Passing raw linker flags via `RUSTFLAGS` invalidates caches globally and breaks `rust-analyzer` or cross-target builds. Cargo provides target-scoped build-script directives that apply only to the current package (never leaking into transitive dependents):

- `cargo::rustc-link-arg=FLAG`: Passes `-C link-arg=FLAG` to all linkable targets of the current package (binaries, cdylibs, examples, tests, benchmarks).
- `cargo::rustc-link-arg-bins=FLAG`: Applies only to binary targets in the package.
- `cargo::rustc-link-arg-bin=BIN=FLAG`: Applies only to the named binary `BIN` (useful for custom linker scripts or `-Wl,--export-dynamic` on an embedded-interpreter executable).
- `cargo::rustc-link-arg-tests=FLAG` / `cargo::rustc-link-arg-examples=FLAG` / `cargo::rustc-link-arg-benches=FLAG`: Scoped to integration tests, examples, or benchmarks.
- `cargo::rustc-cdylib-link-arg=FLAG`: Applies specifically when linking `cdylib` targets (e.g., setting `SONAME` or symbol version scripts).

## 5. Ordering, `links` Key, and Override Interactions

1. **Link order sensitivity**: Unix linkers (`ld`, `lld`) resolve static archive symbols left-to-right. Emit `cargo::rustc-link-lib` directives in dependency order (higher-level wrapper libraries before lower-level system libraries they depend on).
2. **`package.links` uniqueness**: Any `-sys` crate linking a native library should declare `links = "<libname>"` in `Cargo.toml` so Cargo prevents two incompatible versions of the same native library from colliding in one dependency graph and allows downstream `.cargo/config.toml` `[target.<triple>.<links>]` overrides to replace the build script cleanly.
3. **Non-transitivity of `rustc-link-arg*`**: Because `cargo::rustc-link-arg*` does not propagate from a library crate to a downstream binary crate, library authors needing global linker flags must either document required downstream configuration or use `rustc-link-lib` modifiers (`+whole-archive`) instead of raw `-Wl,--whole-archive` flags.
   | Modifier | Default | Behavior and Use Case |
   | --- | --- | --- |
   | `whole-archive` | `-whole-archive` | When `+whole-archive` is set on a `static` library, the linker includes every object file in the archive even if no symbol is directly referenced by Rust code. Essential for C/C++ static initializers, registration macros, or plugin tables that would otherwise be dead-stripped by the linker. |
   | `bundle` | `+bundle` | Controls whether a `static` native library is packed inside the generated Rust `.rlib`. With `+bundle`, downstream crates linking the `.rlib` do not need the native `.a` on disk. With `-bundle`, the archive is not copied into the `.rlib` and is instead linked directly at final binary/cdylib link time (reducing `.rlib` bloat and avoiding duplicate archive copies across workspaces). |
   | `verbatim` | `-verbatim` | When `+verbatim` is set, `rustc` passes `NAME` to the linker without prepending platform prefixes (`lib`) or appending extensions (`.a`, `.so`, `.lib`). Required when linking non-standard filenames such as `foo.o`, versioned `.so.1` files, or Windows libraries with custom extensions. |
