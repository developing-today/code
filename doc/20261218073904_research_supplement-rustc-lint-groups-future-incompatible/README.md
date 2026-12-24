# `rustc` Lint Groups -- `warnings`, `future-incompatible`, and `nonstandard-style`

- **Track / Cells**: Track I (`I445`, `I446`, `I447`)
- **Batch**: `21513-b337` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://doc.rust-lang.org/rustc/lints/groups.html

## 1. Core Built-In Lint Groups

`rustc` organizes individual compiler lints into named groups so teams and build drivers can adjust diagnostic severity coherently via CLI flags (`-A`, `-W`, `-D`, `-F`) or crate attributes (`#![allow(...)]`, `#![warn(...)]`, `#![deny(...)]`, `#![forbid(...)]`):

- **`warnings`**: Meta-group matching every lint currently set to the `warn` level (commonly used as `-D warnings` in CI to fail builds on any active warning).
- **`future-incompatible`**: Lints flagging code patterns that trigger future-compatibility reports and may become hard errors in upcoming compiler releases or editions.
- **`nonstandard-style`**: Lints enforcing Rust naming conventions (such as `non_camel_case_types`, `non_snake_case`, and `non_upper_case_globals`).
- **`unused`**: Lints catching dead code, unused imports, unused variables, and unused `#[must_use]` results.

## 2. Precedence and Ordering Notes

1. Lint flags are evaluated left-to-right on the `rustc` command line, so placing a group flag (`-D warnings`) before a targeted exception (`-A dead_code`) overrides only the specific lint.
2. Combine `--cap-lints warn` for third-party dependency crates so upstream `-D warnings` attributes do not break downstream builds when upgrading `rustc`.
