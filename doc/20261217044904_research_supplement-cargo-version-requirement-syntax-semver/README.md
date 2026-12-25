# Cargo Dependency Version Requirement Syntax & SemVer Compatibility Rules

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track I (`I373`-`I375`), Batch `21513-b283`
- **Primary Source**: https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html

## 1. Cargo's Left-Most Non-Zero SemVer Rule

When declaring registry dependencies in `Cargo.toml`, bare version strings without an explicit operator default to **caret requirements**. Cargo defines two versions as SemVer-compatible if their **left-most non-zero component** in the `(major, minor, patch)` triple is unchanged. This intentionally refines the strict SemVer 2.0.0 specification (which treats all `0.y.z` releases as mutually incompatible) so the Rust ecosystem can resolve compatible `0.x` patch updates predictably.

## 2. Requirement Operators & Equivalent Ranges

### 2.1 Default & Caret (`^`) Requirements

Omitting the leading `^` is the recommended simplified syntax (`log = "1.2.3"` is identical to `log = "^1.2.3"`):

| Requirement | Equivalent Interval | Notes                                                        |
| ----------- | ------------------- | ------------------------------------------------------------ |
| `1.2.3`     | `>=1.2.3, <2.0.0`   | Major is left-most non-zero                                  |
| `1.2`       | `>=1.2.0, <2.0.0`   | Allows minor and patch updates                               |
| `1`         | `>=1.0.0, <2.0.0`   | Allows minor and patch updates                               |
| `0.2.3`     | `>=0.2.3, <0.3.0`   | Minor is left-most non-zero                                  |
| `0.2`       | `>=0.2.0, <0.3.0`   | Allows patch updates within `0.2.x`                          |
| `0.0.3`     | `>=0.0.3, <0.0.4`   | Patch is left-most non-zero; incompatible with other `0.0.x` |
| `0.0`       | `>=0.0.0, <0.1.0`   | Pre-`0.1.0` range                                            |
| `0`         | `>=0.0.0, <1.0.0`   | Any `0.x.y` release                                          |

### 2.2 Tilde (`~`) Requirements

Tilde requirements specify a minimum version with narrower update bounds than caret requirements:

- When **major, minor, and patch** (`~1.2.3`) or **major and minor** (`~1.2`) are specified, only **patch-level** updates are allowed (`>=1.2.3, <1.3.0` and `>=1.2.0, <1.3.0`).
- When only **major** (`~1`) is specified, minor and patch updates are allowed (`>=1.0.0, <2.0.0`).

### 2.3 Wildcard (`*`), Comparison & Multiple Requirements

- **Wildcard requirements**: Allow any version number at the position of `*` (for example `1.*` or `1.2.*`).
- **Comparison requirements**: Explicitly bound versions using `>=`, `>`, `<=`, `<`, or `=` (for exact pinning).
- **Multiple requirements**: Comma-separated predicates are combined with logical AND (for example `>=1.2, <1.5`), enabling upper-bound exclusions or cross-major compatibility ranges when carefully audited.

## 3. Dependency Scopes & Manifest Separation

- **`[dependencies]` vs. `[build-dependencies]` vs. `[dev-dependencies]`**: Cargo keeps runtime, build-script (`build.rs`), and test/example dependencies strictly separate. A crate listed only in `[build-dependencies]` is unavailable to the package's library/binary targets unless also declared in `[dependencies]`, and `[dev-dependencies]` are not propagated to downstream dependents.
- **Workspace inheritance**: Shared version requirements declared under `[workspace.dependencies]` can be inherited via `workspace = true` in member manifests, where member-level `features` are additive and `optional` must be specified at the member level rather than in `[workspace.dependencies]`.
- **Alternate registries**: Dependencies default to `crates.io`; non-default registries are selected per dependency with the `registry = "<name>"` key referencing a registry configured in `.cargo/config.toml`.
