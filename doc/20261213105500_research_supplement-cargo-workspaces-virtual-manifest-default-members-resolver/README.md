# Research Supplement: Cargo Workspaces -- Virtual Manifests, `default-members`, `exclude` & `resolver`

- **Batch**: `21513-b106` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I136`-`I138`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes workspace manifest architecture, package selection defaults, and root-only section rules from [The Cargo Book: Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Shared Artifacts & Root-Only Sections

Every Cargo workspace shares a single `Cargo.lock` file and a single default `target/` output directory at the workspace root. Crucially, the `[patch]`, `[replace]` (deprecated), and `[profile.*]` tables are **only recognized in the root `Cargo.toml`** and are silently ignored if placed inside member crate manifests.

### 2.2 Virtual Manifest vs Root Package & `resolver`

- **Root Package Workspace**: Contains both `[workspace]` and `[package]` in the root `Cargo.toml`. When `default-members` is omitted, commands run in the workspace root operate **only on the root crate itself**.
- **Virtual Workspace**: Contains `[workspace]` without `[package]`. Because a virtual manifest has no root `[package].edition` from which Cargo can infer the feature resolver version, **`resolver` MUST be set explicitly** in `[workspace]` (e.g., `resolver = "2"` or `"3"`) to avoid silently falling back to legacy resolver v1 behavior. When `default-members` is omitted in a virtual workspace, commands in the root operate on **all workspace members** (equivalent to `--workspace`).

### 2.3 Membership Discovery (`members`, `exclude`, `package.workspace`)

- **Automatic Inclusion**: All path dependencies residing inside the workspace directory automatically become workspace members unless explicitly listed in `exclude`.
- **Globs & Exclusions**: `members` accepts glob patterns (such as `"crates/*"`), and `exclude` removes specific directories (e.g., standalone tools, benchmarks, or test fixtures) from glob matches or automatic path-dependency discovery.
- **Explicit Override**: Cargo walks parent directories to locate a workspace root; crates outside the workspace directory tree can opt in via `package.workspace = "../path/to/root"`.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                           | Guardrail                                                                                                                     |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- |
| Virtual workspace silently uses resolver v1                 | Omitting `resolver = "2"` (or `"3"`) in a `[workspace]`-only root `Cargo.toml`       | Always declare `[workspace].resolver` explicitly in every virtual workspace root                                              |
| Member crate `[profile.release]` or `[patch]` has no effect | Cargo ignores `[profile.*]` and `[patch]` tables outside the workspace root manifest | Centralize all `[profile.*]` and `[patch]` tables in the root `Cargo.toml`                                                    |
| Unintended crates pulled into `cargo test`                  | Path dependencies inside the workspace tree are auto-included as members             | List standalone fixtures or isolated sub-workspaces under `[workspace].exclude` and scope root defaults via `default-members` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Workspaces -- The Cargo Book (Rust Documentation)](https://doc.rust-lang.org/cargo/reference/workspaces.html)
