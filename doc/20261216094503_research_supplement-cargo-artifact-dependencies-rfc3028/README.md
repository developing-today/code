# Cargo Artifact Dependencies (RFC 3028 / `-Z bindeps`)

- **Batch**: `21513-b245` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I322`-`I324`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Motivation: Replacing Recursive Cargo Invocations

Historically, Cargo dependency declarations only built a dependency's `[lib]` target (`lib`, `rlib`, or `proc-macro`). Crates that needed a compiled CLI tool during `build.rs` or needed to embed a compiled `cdylib`/`staticlib` had to invoke `cargo` recursively inside build scripts -- breaking unified dependency resolution, offline vendoring, flag propagation, and package metadata completeness.

RFC 3028 (tracked under `rust-lang/cargo#9096`, nightly flag `-Z bindeps`) extends Cargo's dependency syntax so packages can declare compile-time dependencies on `bin`, `cdylib`, and `staticlib` artifacts in `[dependencies]`, `[build-dependencies]`, and `[dev-dependencies]`.

## 2. Manifest Syntax and Target Selection

```toml
[build-dependencies]
codegen-tool = { version = "1.0", artifact = "bin" }

[dependencies]
mypreload = { version = "1.2.3", artifact = "cdylib" }
zoo = { version = "1.0", artifact = ["bin:cat", "bin:dog"], lib = true }
```

| Field      | Semantics                                                                                                                                                     |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `artifact` | String or array selecting built targets: `"bin"` (all `[[bin]]` targets), `"bin:<bin-name>"` (specific binary), `"cdylib"`, or `"staticlib"`.                 |
| `lib`      | Optional boolean (defaults to `false` when `artifact` is set). Set `lib = true` to also link the dependency's Rust `[lib]` target normally.                   |
| `target`   | Optional target triple or `"target"` to build the artifact for the same target triple as the depending crate during cross-compilation (rather than the host). |

## 3. Compile-Time Environment Variables and Scope

Cargo exposes both the artifact root directory and exact platform-independent file paths (abstracting `.exe`, `lib*.so`, `*.dll` naming differences) through environment variables whose `<DEP>` segment uses the uppercased, underscore-normalized dependency name (honoring manifest renames):

- **`CARGO_BIN_FILE_<DEP>_<BIN>` / `CARGO_CDYLIB_FILE_<DEP>` / `CARGO_STATICLIB_FILE_<DEP>`**: Supplied to `build.rs` for `[build-dependencies]` and accessible via `env!(...)` / `include_bytes!(env!(...))` during crate compilation (`[dependencies]`) or test/example/bench compilation (`[dev-dependencies]`).
- **Build-time scope only**: RFC 3028 supplies artifacts strictly at build/test time; distributing runtime-loaded binaries or shared libraries for installed crates remains outside Cargo's scope.

## 4. Sources

- Rust RFC 3028 (`cargo-binary-dependencies`): https://rust-lang.github.io/rfcs/3028-cargo-binary-dependencies.html
- Cargo Tracking Issue #9096 (`Z-bindeps`): https://github.com/rust-lang/cargo/issues/9096
- The Cargo Book -- Unstable Features (`artifact-dependencies`): https://doc.rust-lang.org/beta/cargo/reference/unstable.html
  | Field | Semantics |
  | --- | --- |
  | `artifact` | String or array selecting built targets: `"bin"` (all `[[bin]]` targets), `"bin:<bin-name>"` (specific binary), `"cdylib"`, or `"staticlib"`. |
  | `lib` | Optional boolean (defaults to `false` when `artifact` is set). Set `lib = true` to also link the dependency's Rust `[lib]` target normally. |
  | `target` | Optional target triple or `"target"` to build the artifact for the same target triple as the depending crate during cross-compilation (rather than the host). |
