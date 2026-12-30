# Research Supplement: Cargo Profiles (`[profile.*]`) and Custom Inheritance (I313-I315)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track I (`I313`-`I315`)
- **Batch / Seat**: `21513-b238` (`code-producer-seat`)
- **Primary Sources**:
  - The Cargo Book -- Profiles: https://doc.rust-lang.org/cargo/reference/profiles.html
  - The Cargo Book -- Configuration: https://doc.rust-lang.org/cargo/reference/config.html

## 1. Built-In Profiles and Override Hierarchy

Cargo provides four built-in profiles (`dev`, `release`, `test` which inherits from `dev`, and `bench` which inherits from `release`) configured in the workspace root `Cargo.toml` under `[profile.<name>]`. Profile settings can also be overridden from `.cargo/config.toml` or `CARGO_PROFILE_*` environment variables, which take precedence over `Cargo.toml`.

## 2. Core Compiler-Flag Controls

- **`opt-level`** (`-C opt-level`): Controls LLVM optimization level (`0` for fast debug builds, `3` for maximum speed, `"s"` / `"z"` for binary size). Higher levels increase compile time and can reorder code in ways that degrade debugger stepping.
- **`lto`** (`-C lto`): Controls LLVM link-time optimization:
  - `false` (default): "Thin local LTO" across codegen units within the local crate only (skipped if `codegen-units = 1` or `opt-level = 0`).
  - `"thin"`: Cross-crate thin LTO delivering near-fat performance gains at substantially lower link time.
  - `true` or `"fat"`: Whole-program optimization across all crates in the dependency graph.
  - `"off"`: Disables LTO completely.
- **`debug`**, **`split-debuginfo`**, and **`strip`**: Control `-C debuginfo`, whether debug info is packed into the binary or placed adjacent (default `unpacked` on macOS when debug info is enabled), and whether symbols or debuginfo are stripped from the final artifact (`-C strip`).
- **`debug-assertions`** and **`overflow-checks`**: Control `cfg(debug_assertions)` (`debug_assert!`) and runtime integer overflow panics (`-C overflow-checks`).
- **`panic`** (`"unwind"` | `"abort"`): Controls `-C panic`. Importantly, tests, benchmarks, build scripts, and proc-macros ignore `panic = "abort"` because the standard `rustc` test harness requires unwind behavior (unless using unstable `-Z panic-abort-tests`).

## 3. Custom Profiles with `inherits`

User-defined profiles extend an existing profile via `inherits` and are selected with `cargo build --profile <name>`:

```toml
[profile.release-lto]
inherits = "release"
lto = true
```

Custom profiles allow repositories to maintain fast CI/staging release builds alongside heavier distribution profiles (`lto = "thin"` or `"fat"`, `strip = "symbols"`) without mutating default `[profile.release]` compile times.

## 4. Spec-Gen Design Implications

1. **Workspace-root placement**: Profile tables in member crate manifests are ignored in Cargo workspaces; build specs must place all `[profile.*]` tables in the root workspace `Cargo.toml`.
2. **Release profiling vs. distribution**: Use a custom `[profile.dist]` inheriting from `release` for `lto = "fat"` and `strip = "symbols"`, while keeping a separate profiling profile with `debug = "line-tables-only"` or `debug = true` for flamegraphs.
3. **Panic-abort test awareness**: Never assume `panic = "abort"` in `[profile.release]` applies during `cargo test`; verify abort-sensitive paths explicitly in integration binaries.
