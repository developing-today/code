# Research Supplement: `rustc` Lint Levels and CLI Flags

- **Track / Cells**: Track I (`I430`-`I432`)
- **Batch**: `21513-b326`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Lint Levels - The rustc book](https://doc.rust-lang.org/rustc/lints/levels.html)

## 1. The Five Lint Levels and CLI Flags

`rustc` classifies lint diagnostics into five enforcement levels, controllable via source attributes (`#[allow(...)]`, `#[warn(...)]`, `#[deny(...)]`, `#[forbid(...)]`) and compiler command-line flags:

| Level        | CLI Flag              | Source Attribute             | Behavior                                                                                                                 |
| :----------- | :-------------------- | :--------------------------- | :----------------------------------------------------------------------------------------------------------------------- |
| `allow`      | `-A <LINT>`           | `#[allow(lint)]`             | Suppresses the lint diagnostic completely.                                                                               |
| `warn`       | `-W <LINT>`           | `#[warn(lint)]`              | Emits a warning diagnostic without failing compilation.                                                                  |
| `force-warn` | `--force-warn <LINT>` | _(CLI only -- no attribute)_ | Forces a warning to be emitted even if overridden by `allow` attributes in source, without turning it into a hard error. |
| `deny`       | `-D <LINT>`           | `#[deny(lint)]`              | Causes a compilation error when triggered (can still be overridden in inner scopes unless forbidden).                    |
| `forbid`     | `-F <LINT>`           | `#[forbid(lint)]`            | Same hard error as `deny`, and prevents inner attributes from lowering the lint level back to `allow` or `warn`.         |

## 2. Key Semantic Distinctions

- **`--force-warn` Is Strictly CLI-Only**: The `rustc` book explicitly notes that while `allow`, `warn`, `deny`, and `forbid` work via both attributes and CLI flags, **there is no way to set a lint to `force-warn` using a source attribute**. This makes `--force-warn` uniquely valuable in CI and workspace audits when you want to surface suppressed warnings across a codebase without breaking builds via `-D`.
- **Multiple Lints**: Multiple lints can be passed in a single invocation, and CLI flags are evaluated in order (with `--cap-lints` providing an upper ceiling for dependency builds).

## 3. CI and Workspace Governance Takeaways

1. **Non-Breaking Audits with `--force-warn`**: Use `RUSTFLAGS="--force-warn <lint>"` in CI telemetry pipelines to measure lint debt across crates that contain `#[allow(...)]` suppressions, before escalating to `-D`.
2. **Safety Invariants with `-F` / `#![forbid(...)]`**: Reserve `forbid` (e.g., `#![forbid(unsafe_code)]`) for crate-wide invariants that must never be locally bypassed by an inner `#[allow(...)]`.
3. **Avoid Blind `-D warnings` on Downstream Builds**: Escalating all warnings to errors via `-D warnings` can break builds on newer compiler versions when new lints are introduced; prefer targeted `-D <specific-lint>` or `--force-warn` in long-lived branches.
   | Level | CLI Flag | Source Attribute | Behavior |
   | :--- | :--- | :--- | :--- |
   | `allow` | `-A <LINT>` | `#[allow(lint)]` | Suppresses the lint diagnostic completely. |
   | `warn` | `-W <LINT>` | `#[warn(lint)]` | Emits a warning diagnostic without failing compilation. |
   | `force-warn` | `--force-warn <LINT>` | _(CLI only -- no attribute)_ | Forces a warning to be emitted even if overridden by `allow` attributes in source, without turning it into a hard error. |
   | `deny` | `-D <LINT>` | `#[deny(lint)]` | Causes a compilation error when triggered (can still be overridden in inner scopes unless forbidden). |
   | `forbid` | `-F <LINT>` | `#[forbid(lint)]` | Same hard error as `deny`, and prevents inner attributes from lowering the lint level back to `allow` or `warn`. |
