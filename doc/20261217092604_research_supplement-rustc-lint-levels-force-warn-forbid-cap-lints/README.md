# `rustc` Lint Levels: `allow`, `expect`, `warn`, `force-warn`, `deny`, `forbid`, and `--cap-lints`

- **Batch**: `21513-b292` (`Track I`, cells `I385`-`I387`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/rustc/lints/levels.html (The rustc book -- Lint Levels)
  - https://doc.rust-lang.org/rustc/command-line-arguments.html (The rustc book -- Command-line Arguments)

## 1. The Six Lint Levels

`rustc` classifies every lint at one of six levels (each lint also ships with a compiler-defined default level):

| Level        | Attribute Form    | CLI Flag             | Behavior                                                                                                                                            |
| :----------- | :---------------- | :------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------- |
| `allow`      | `#[allow(lint)]`  | `-A lint`            | Suppresses the lint completely                                                                                                                      |
| `expect`     | `#[expect(lint)]` | N/A (attribute-only) | Suppresses the lint **and** emits `unfulfilled_lint_expectations` if the lint does not actually trigger in the annotated scope                      |
| `warn`       | `#[warn(lint)]`   | `-W lint`            | Emits a compiler warning without failing compilation                                                                                                |
| `force-warn` | N/A (CLI-only)    | `--force-warn lint`  | Forces the lint to emit a warning even if overridden in source via `#[allow]` or `#[deny]` (useful for CI/migration audits without breaking builds) |
| `deny`       | `#[deny(lint)]`   | `-D lint`            | Turns the lint into a hard compile error, unless lowered in an inner scope via `#[allow]` / `#[warn]`                                               |
| `forbid`     | `#[forbid(lint)]` | `-F lint`            | Turns the lint into a hard compile error and **prevents** inner attributes (such as `#[allow]` or `#[warn]`) from lowering it                       |

## 2. Precedence Between CLI Flags and Source Attributes

- **Order on CLI**: Multiple `-A`, `-W`, `-D`, `-F`, and `--force-warn` flags are evaluated left-to-right, so later flags override earlier ones for the same lint or lint group (for example, `-D warnings` after `-W unused` promotes warnings to errors).
- **CLI vs. Attributes**: Standard `-A`/`-W`/`-D` flags establish crate-level defaults that source attributes (`#[allow]`, `#[warn]`, `#[deny]`) can refine on narrower scopes. By contrast, `-F` (`forbid`) locks out weakening attributes in source, and `--force-warn` overrides both `#[allow]` and `#[deny]` so the lint is guaranteed to surface as a warning without aborting compilation.
- **Tool Prefixes**: Tool-specific lints use prefixes such as `clippy::...` or `rustdoc::...` (e.g., `-W clippy::pedantic`), while built-in compiler lints use unprefixed names or `rust::...`.

## 3. Capping Lints with `--cap-lints`

`--cap-lints LEVEL` places an upper bound on **all** lint levels -- including `deny` and `forbid` -- so that no lint can exceed `LEVEL`:

- For example, `rustc --cap-lints warn` downgrades both `#[deny(...)]` and `#[forbid(...)]` lints to warnings, and `--cap-lints allow` suppresses all lint diagnostics completely.
- **Cargo Ecosystem Role**: Cargo passes `--cap-lints allow` when compiling external dependency crates from registries or git sources so that newly added `rustc` warnings or `#[deny(warnings)]` in upstream crates do not break downstream builds when upgrading the Rust toolchain.

## 4. Practical CI Recommendations

- Prefer `--force-warn <lint-group>` in migration checks (such as edition compatibility audits) to observe every occurrence across a crate even where `#[allow]` is present, without turning warnings into immediate build failures.
- Avoid putting `#![deny(warnings)]` directly in library crate source (pass `-D warnings` via `RUSTFLAGS` in CI instead) so toolchain upgrades remain non-breaking for local development and downstream consumers.
