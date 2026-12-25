# Research Supplement: Cargo Profiles -- `build-override`, Per-Package Overrides & `split-debuginfo`

- **Batch**: `21513-b94` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I121`-`I123`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Cargo profile inheritance and selective optimization overrides from [Profiles -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/profiles.html) and [Configuration -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/config.html). It documents the built-in profile inheritance hierarchy, `[profile.<name>.build-override]` defaults for build scripts and proc-macros, `[profile.<name>.package.<name>]` selective optimization, and `split-debuginfo` configuration.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Built-In Profiles & Inheritance

Cargo defines built-in profiles and supports custom profiles using `inherits = "<base>"`:

- **`dev`**: Fast compile defaults (`incremental = true`, `codegen-units = 256`, `panic = "unwind"`).
- **`test`** and **`debug`**: Both inherit from `dev` (`[profile.test] inherits = "dev"`, `[profile.debug] inherits = "dev"`).
- **`release`**: Optimized production defaults (`opt-level = 3`, `debug = false`, `strip = "none"`, `debug-assertions = false`, `overflow-checks = false`, `lto = false`, `incremental = false`, `codegen-units = 16`, `rpath = false`, platform-specific `split-debuginfo`).
- **`bench`**: Inherits from `release` (`[profile.bench] inherits = "release"`).

### 2.2 `[profile.<name>.build-override]`

To keep compile times fast, Cargo defaults **all** profiles (including `release`) to **not** optimize build dependencies (build scripts `build.rs`, procedural macros, and their transitive dependencies) and avoids generating debuginfo for them when they are not also runtime dependencies:

- Default `dev` & `release` build-override: `opt-level = 0`, `codegen-units = 256` (and `debug = false` when possible in `dev`).
- **Debugging Build/Proc-Macro Panics**: Setting `[profile.dev.build-override] debug = true` restores full backtraces when diagnosing crashes inside `build.rs` or proc-macros.
- **Environment Override**: Configurable via `CARGO_PROFILE_<name>_BUILD_OVERRIDE_<key>` in `.cargo/config.toml` or CI environment variables.

### 2.3 Per-Package Overrides (`[profile.<name>.package.<spec>]`) & `split-debuginfo`

- **Hot Dependencies in `dev`**: Workspaces with heavy compute/crypto/image/game dependencies can optimize dependencies in `dev` (`[profile.dev.package."*"] opt-level = 2` or per-crate `[profile.dev.package.foo] opt-level = 3`) while keeping local workspace crates at `opt-level = 0` for fast incremental rebuilds.
- **`split-debuginfo`**: Controls whether debuginfo is packed into the final binary or emitted as separate platform-native artifacts (e.g., `.dwp`/`.dSYM` files), significantly reducing link times during iterative development and enabling stripped production binaries with archived symbol files.

## 3. Build-Performance Guardrails

| Hazard                                                          | Root Cause                                                                 | Guardrail                                                                                                          |
| --------------------------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| Sluggish `cargo test` / dev runtime on crypto or parsing crates | All dependencies compiled at `opt-level = 0` in `dev`                      | Add `[profile.dev.package."*"] opt-level = 2` (or target specific hot crates) in the root workspace `Cargo.toml`   |
| Unreadable backtraces from panicking `build.rs` or proc-macros  | `build-override` defaults to `debug = false`                               | Temporarily set `[profile.dev.build-override] debug = true` (or via `CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG=true`) |
| Profile overrides silently ignored in member crates             | Cargo only reads `[profile.*]` tables from the workspace root `Cargo.toml` | Define all `[profile.*]` and override tables exclusively in the workspace root manifest (or `.cargo/config.toml`)  |
| Slow linking on macOS/Linux debug builds                        | Packing full DWARF debuginfo into every linked binary                      | Configure platform-appropriate `split-debuginfo` (`unpacked` / `packed`) in `[profile.dev]`                        |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Profiles -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/profiles.html)
- [Configuration -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/config.html)
