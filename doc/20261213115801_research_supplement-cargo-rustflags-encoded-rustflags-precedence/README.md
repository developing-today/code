# Research Supplement: Cargo `RUSTFLAGS` & `CARGO_ENCODED_RUSTFLAGS` -- Precedence & Build-Script Visibility

- **Batch**: `21513-b108` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I139`-`I141`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes how Cargo selects extra `rustc` flags across environment variables and configuration files, why those sources do not merge, and how build scripts inspect active flags, grounded in [Configuration -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/config.html) and [Environment Variables -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/environment-variables.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Four Mutually Exclusive Flag Sources (Strict Precedence, No Merging)

Cargo checks four sources of extra `rustc` flags in strict priority order and uses **only the first source that is set** (flags from lower-priority sources are silently ignored rather than concatenated):

1. **`CARGO_ENCODED_RUSTFLAGS`**: Environment variable whose arguments are separated by the ASCII Unit Separator (`0x1f`), eliminating whitespace-splitting ambiguities for paths or linker arguments containing spaces.
2. **`RUSTFLAGS`**: Environment variable split on ASCII whitespace.
3. **`target.<triple>.rustflags` and `target.<cfg>.rustflags`**: Target-specific entries in `.cargo/config.toml` (or their corresponding environment/CLI overrides).
4. **`build.rustflags` / `CARGO_BUILD_RUSTFLAGS`**: Global fallback configuration in `.cargo/config.toml` or environment.

Across configuration layers in general, `--config` CLI arguments take precedence over environment variables, which in turn take precedence over `.cargo/config.toml` files.

### 2.2 Build-Script (`build.rs`) Visibility Since Rust 1.55

- Cargo strips `RUSTFLAGS` from the environment passed to `build.rs` scripts (since Rust 1.55) so build scripts do not break on naive whitespace splitting or stale environment state.
- Build scripts that need to inspect the effective `rustc` flags must read **`CARGO_ENCODED_RUSTFLAGS`** and split on ``.

## 3. Architecture & Operational Guardrails

| Hazard                                                                   | Root Cause                                                                                           | Guardrail                                                                                                                           |
| ------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Repo `.cargo/config.toml` `target.*.rustflags` silently disappears in CI | CI exports `RUSTFLAGS` (e.g., `-D warnings`), completely overriding lower-priority config-file flags | Use `CARGO_ENCODED_RUSTFLAGS` intentionally or pass explicit `--config` / workspace lints (`[lints]`) instead of ad-hoc `RUSTFLAGS` |
| Linker flags with spaces break under `RUSTFLAGS`                         | `RUSTFLAGS` splits arguments strictly on whitespace                                                  | Encode flags with `0x1f` in `CARGO_ENCODED_RUSTFLAGS` or pass an array in `.cargo/config.toml`                                      |
| `build.rs` sees empty `RUSTFLAGS`                                        | Cargo strips `RUSTFLAGS` from build-script environments since Rust 1.55                              | Read `CARGO_ENCODED_RUSTFLAGS` and split on `0x1f` inside `build.rs`                                                                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Configuration -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/config.html)
- [Environment Variables -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/environment-variables.html)
