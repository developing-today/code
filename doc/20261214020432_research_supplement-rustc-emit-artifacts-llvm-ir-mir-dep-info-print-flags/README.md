# Research Supplement: `rustc` `--emit` Artifacts & `--print` Introspection Flags

- **Batch**: `21513-b137` (`code-producer-seat`)
- **Track / Cells**: Track I (`I178`-`I180`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `rustc` artifact emission (`--emit`), output-path precedence (`=PATH`, `-o`, `--out-dir`, `-C extra-filename`), stdout streaming rules, and `--print` compiler introspection from [The rustc Book: Command-line Arguments](https://doc.rust-lang.org/beta/rustc/command-line-arguments.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `--emit` Artifact Kinds & Output Routing

- **Supported Emission Kinds**: `--emit [asm|llvm-bc|llvm-ir|obj|metadata|link|dep-info|mir][=PATH]` selects which compiler outputs to materialize:
  - Textual IR/diagnostic outputs: `asm`, `llvm-ir`, `mir` (`CRATE_NAME.mir`), and `dep-info` (Makefile-style dependency graph for build systems).
  - Binary outputs: `llvm-bc` (LLVM bitcode), `obj` (`CRATE_NAME.o`), `metadata` (`.rmeta` for pipelined checking), and `link` (final crate artifact governed by `--crate-type`).
- **Path Precedence Rules**:
  - An explicit per-kind `=PATH` takes precedence over `-o`.
  - `-o FILENAME` sets the output filename, **except** it is ignored when multiple `--emit` kinds are requested without explicit per-kind paths; `-o` also overrides `--out-dir`.
  - Without `-o` or `=PATH`, files are written to `--out-dir DIR` (defaulting to the current directory), with optional suffixing via `-C extra-filename`.
- **Stdout Emission (`-`)**: Specifying `-` as the path (e.g., `--emit=llvm-ir=-,mir` or `-o -`) streams that output to stdout. Text kinds (`asm`, `dep-info`, `llvm-ir`, `mir`) can stream freely, whereas **binary output types can only be written to stdout if stdout is not a tty**.

### 2.2 `--print` Compiler & Target Introspection

- **Machine-Readable Queries**: `--print` queries compiler/target metadata without hardcoding toolchain paths, supporting `crate-name`, `file-names`, `sysroot`, `target-libdir`, `cfg`, `target-list`, `target-cpus`, `target-features`, `relocation-models`, `code-models`, `tls-models`, `target-spec-json`, `native-static-libs`, `stack-protector-strategies`, and `link-args`.

## 3. Architecture & Operational Guardrails

| Hazard                                               | Root Cause                                                                      | Guardrail                                                                                                                    |
| ---------------------------------------------------- | ------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `-o` silently ignored in multi-artifact builds       | Passing `-o out` alongside `--emit=link,dep-info` without per-kind `=PATH`      | Use `--out-dir` or explicit `--emit=link=OUT,dep-info=DEP` in custom build scripts and Bazel/Nix rules                       |
| Broken terminal or refused output on `-o -`          | Streaming binary `--emit=obj=-` or `llvm-bc=-` when stdout is attached to a tty | Pipe stdout to a file/consumer or restrict tty streaming to text kinds (`asm`, `llvm-ir`, `mir`, `dep-info`)                 |
| Stale incremental rebuilds in external build systems | Omitting `--emit=dep-info` when invoking `rustc` outside Cargo                  | Always emit `dep-info` and feed it to the build graph so `include_str!`/`include_bytes!` and module changes trigger rebuilds |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Command-line Arguments -- The rustc Book (Rust Documentation)](https://doc.rust-lang.org/beta/rustc/command-line-arguments.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | `-o` silently ignored in multi-artifact builds | Passing `-o out` alongside `--emit=link,dep-info` without per-kind `=PATH` | Use `--out-dir` or explicit `--emit=link=OUT,dep-info=DEP` in custom build scripts and Bazel/Nix rules |
  | Broken terminal or refused output on `-o -` | Streaming binary `--emit=obj=-` or `llvm-bc=-` when stdout is attached to a tty | Pipe stdout to a file/consumer or restrict tty streaming to text kinds (`asm`, `llvm-ir`, `mir`, `dep-info`) |
  | Stale incremental rebuilds in external build systems | Omitting `--emit=dep-info` when invoking `rustc` outside Cargo | Always emit `dep-info` and feed it to the build graph so `include_str!`/`include_bytes!` and module changes trigger rebuilds |
