# Research Supplement: `cargo fix` -- Edition Migrations, `--broken-code` & VCS Safety Guards

- **Batch**: `21513-b162` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I211`-`I213`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [cargo fix - The Cargo Book](https://doc.rust-lang.org/cargo/commands/cargo-fix.html), covering how `cargo fix` automatically applies machine-applicable compiler lint suggestions, manages Rust edition migrations, handles pre-existing compilation errors, and protects uncommitted source trees.

## 2. Edition Migrations & Multi-Configuration Coverage (`I211`)

- **`--edition` and `--edition-idioms`**: `cargo fix --edition` applies compatibility lints required to migrate a crate to the next Rust edition before bumping `edition` in `Cargo.toml`, while `cargo fix --edition-idioms` applies optional idiomatic lints for the current edition.
- **Repeat across feature and target matrices**: Because `rustc` only analyzes code compiled under the active feature set and `cfg(...)` target configuration, the Cargo Book advises running `cargo fix --edition` multiple times with different feature/target combinations (for example, `--all-targets`, `--all-features`, or platform-specific targets) so conditionally compiled modules are not missed.

## 3. Working-Tree Safety Guards (`I212`)

- **Clean VCS tree by default**: To make automated edits easy to review or revert, `cargo fix` refuses to run when the working directory has uncommitted or staged VCS changes.
- **Explicit overrides**:
  - `--allow-dirty`: Allows fixing code even when the working directory contains uncommitted changes (including staged changes).
  - `--allow-staged`: Allows fixing code when changes are staged in the index, while still protecting unstaged working-tree edits.

## 4. Handling Pre-Existing Errors with `--broken-code` (`I213`)

- **`--broken-code`**: By default, `cargo fix` expects the crate to compile cleanly before applying fixes and verifies that fixes do not break compilation. Passing `--broken-code` allows `cargo fix` to apply machine-applicable suggestions even when the crate already has compiler errors -- useful mid-refactor or after breaking dependency upgrades, though the resulting tree still requires manual verification.

## 5. Actionable Engineering & Workspace Takeaways

1. **Commit before running `cargo fix --edition`**: Keep automated lint rewrites in a dedicated commit so reviewers can audit mechanical changes separately from manual fixes.
2. **Sweep feature flags and targets during edition upgrades**: Run `cargo fix --edition --all-targets` across key feature matrices before changing `edition` in `Cargo.toml`.
3. **Reserve `--broken-code` for mid-refactor recovery**: Always run full `cargo test` and inspect `git diff` after `--broken-code` edits.

## 6. References

- [cargo fix - The Cargo Book](https://doc.rust-lang.org/cargo/commands/cargo-fix.html)
