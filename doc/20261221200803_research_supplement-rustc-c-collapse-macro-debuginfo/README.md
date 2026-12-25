# Research Supplement: `rustc -C collapse-macro-debuginfo` Codegen Option

- **Batch / Cell**: `21513-b506` / Track I (`I670-I672`)
- **Primary Reference**: The rustc book -- Codegen Options (`-C collapse-macro-debuginfo`) (`https://doc.rust-lang.org/rustc/codegen-options/index.html#collapse-macro-debuginfo`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Accepted Values

When Rust compiles macro invocations (`println!`, `vec!`, `assert_eq!`, custom `macro_rules!`, or proc-macros), expanded AST nodes carry spans pointing into the macro definition file rather than the caller's source line. Without collapsing, stepping through code in GDB, LLDB, or VS Code jumps erratically into standard-library or third-party macro definitions.

`-C collapse-macro-debuginfo=<value>` controls whether rustc collapses DWARF/PDB debug source locations for macro expansions to the macro **call site**:

- **`external`** (default): Collapses debuginfo locations for macros defined in **external crates** (such as `std`, `core`, and Cargo dependencies) to the invocation site, while preserving expansion-site locations for macros defined in the **current crate**.
- **`yes`**: Collapses debuginfo locations for **all** macro expansions (both local and external crates) to the invocation site.
- **`no`**: Disables collapsing; emits the original expansion-site file and line numbers for all macro-generated code.

## 2. Interaction with `#[collapse_debuginfo(...)]`

Rust also supports the per-macro attribute `#[collapse_debuginfo(yes | no | external)]` on `macro_rules!` definitions:

- When `-C collapse-macro-debuginfo` is explicitly set to `yes` or `no` on the command line, the CLI flag overrides default behavior for macro debuginfo collapsing across the compilation unit.
- Standard library macros rely on `external` collapsing so stepping over `println!(...)` or `format!(...)` stays on the user's line rather than entering `library/std/src/macros.rs`.

## 3. Practical Debugging and Profiling Trade-Offs

- **Stepping ergonomics (`external` or `yes`)**: Eliminates noisy jumps into boilerplate macro definitions during interactive debugging and produces cleaner stack frames and line-number mappings in crash backtraces.
- **Debugging complex local macros (`no`)**: Temporarily passing `-C collapse-macro-debuginfo=no` allows stepping line-by-line inside a macro's generated body when diagnosing panics or subtle control flow inside macro arms.
- **Codegen neutrality**: Collapsing only affects debuginfo metadata (DWARF `.debug_line` / PDB line tables) and does not change runtime instructions or optimization semantics.
