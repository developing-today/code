# Research Supplement: `rustc` Codegen Units (`-C codegen-units`) & Incremental Compilation

- **Batch**: `21513-b119` (`code-producer-seat`)
- **Track / Cells**: Track I (`I154`-`I156`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `rustc` code generation unit (CGU) partitioning, incremental compilation caching scope, and build-time vs. runtime-performance trade-offs from [The `rustc` Book: Codegen Options](https://doc.rust-lang.org/rustc/codegen-options/index.html) and [The Cargo Book: Profiles](https://doc.rust-lang.org/cargo/reference/profiles.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Codegen Units (`-C codegen-units`): Parallelism vs. Optimization

- **Crate Partitioning**: `-C codegen-units=<N>` (`N > 0`) controls the maximum number of code generation units a crate is split into so LLVM can optimize and emit object code in parallel across CPU cores.
- **Defaults**: When unspecified, `rustc` defaults to **`16`** codegen units for non-incremental builds (such as `[profile.release]`) and **`256`** codegen units for incremental builds (such as `[profile.dev]`), enabling finer-grained reuse of unchanged CGUs during edit-compile cycles.
- **Runtime Trade-Off**: Splitting a crate across multiple CGUs speeds up compilation but restricts cross-module inlining and interprocedural optimization within the crate. Setting `codegen-units = 1` (often paired with `lto = "thin"` or `lto = true` in release profiles) maximizes runtime optimization at the cost of slower, single-threaded LLVM codegen for that crate.

### 2.2 Incremental Compilation Scope & `CARGO_INCREMENTAL`

- **Workspace & Path Scope**: Cargo enables incremental compilation (`incremental = true`) by default in `[profile.dev]` and disables it in `[profile.release]`. Incremental artifacts are stored in the `target/` directory and are used **only for workspace members and `path` dependencies** (never for external registry/git crates, which are compiled once and cached as `.rlib`s).
- **Global Override**: The `CARGO_INCREMENTAL` environment variable (`0` or `1`) overrides profile `incremental` settings globally -- commonly set to `CARGO_INCREMENTAL=0` on ephemeral CI runners where cold caches cannot benefit from incremental metadata and instead pay disk I/O and 256-CGU overhead.

## 3. Architecture & Operational Guardrails

| Hazard                                              | Root Cause                                                                                                          | Guardrail                                                                                                                                         |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Bloated CI cache & slower cold CI builds            | Running ephemeral CI builds with default `dev` incremental compilation enabled (`256` CGUs + disk dep-graph writes) | Set `CARGO_INCREMENTAL=0` in clean/ephemeral CI jobs to avoid writing unused incremental caches and lower CGU overhead                            |
| Suboptimal hot-loop performance in release binaries | Relying on default `codegen-units = 16` without LTO for CPU-bound binaries                                          | Benchmark `codegen-units = 1` (or `lto = "thin"`) in `[profile.release]` when peak runtime throughput outweighs build time                        |
| Slow local edit-compile loops                       | Overriding `[profile.dev]` with `codegen-units = 1` or `incremental = false`                                        | Keep `incremental = true` and high `codegen-units` for `dev`; isolate heavy optimization flags to `release` or a dedicated `bench`/`dist` profile |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Codegen Options -- The `rustc` Book](https://doc.rust-lang.org/rustc/codegen-options/index.html)
- [Profiles -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/profiles.html)
