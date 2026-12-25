# Research Supplement: Cargo Dependency Overrides (`[patch]`, `[replace]`, and `paths`)

- **Batch**: `21513-b234` | **Track**: `I` (`I307`-`I309`)
- **Primary Source**: [The Cargo Book: Overriding Dependencies](https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. I307 -- `[patch]` Table Semantics and Source Targeting

Cargo's `[patch]` manifest section allows a workspace or top-level binary crate to substitute an unpublished local path, git branch/commit, or alternate registry crate for any direct or transitive dependency in the dependency graph.

- **Source-Keyed Sub-Tables**: Each key under `[patch]` names the **original source being patched** -- either a registry name (`[patch.crates-io]`) or a quoted git repository URL (`[patch."https://github.com/org/repo"]`). Inside the sub-table, entries use standard dependency syntax (`crate_name = { path = "../local" }` or `{ git = "...", rev = "..." }`).
- **Workspace-Root-Only Scope**: Cargo **ONLY** honors `[patch]` (and deprecated `[replace]`) in the root `Cargo.toml` of the workspace or top-level package. Any `[patch]` section declared inside a member crate or transitive dependency is silently ignored.
- **SemVer Compatibility Matching**: A patched crate is injected into the target source's available versions; Cargo selects it only when its `Cargo.toml` version satisfies the SemVer requirement declared by dependents (e.g., `uuid = "1.0"` matches `>=1.0.0, <2.0.0`, and Cargo resolves to the highest compatible version). If the patched crate has the exact same version as an existing crate in the source, the original is replaced.

## 2. I308 -- Multi-Version Rollouts and `.cargo/config.toml` `paths` Overrides

- **Gradual Breaking-Change Rollout**: Because `[patch]` respects SemVer boundaries, a workspace can patch a `2.0.0` local version of a library alongside `1.x.y` dependents so migrated crates resolve `2.0.0` while unmigrated crates continue resolving `1.x.y` without flag-day breakage.
- **Local-Only `.cargo/config.toml` `paths` Overrides**: When developers want a strictly local override without modifying version-controlled `Cargo.toml`, `.cargo/config.toml` supports `paths = ["/path/to/crate"]`.
- **Graph-Mutation Restriction on `paths`**: Unlike `[patch]`, `.cargo/config.toml` `paths` overrides **cannot change the structure of the dependency graph** -- the overridden crate's `Cargo.toml` dependencies MUST match the locked dependency set exactly (for example, adding a new dependency to the overridden crate requires `[patch]` instead of `paths`).

## 3. I309 -- `[replace]` Deprecation and Spec-Gen Invariants

- **`[patch]` vs. Deprecated `[replace]`**: `[replace]` required exact `name:version` keys and could only swap already-published versions; `[patch]` supersedes it by supporting unpublished minor/major versions, git sources, and multiple simultaneous versions.
- **Unused-Patch Warnings and Lockfile Hygiene**: If a `[patch]` entry's version does not match any SemVer requirement in the dependency graph (or points to a wrong source URL), Cargo emits an unused-patch warning and silently uses the upstream crate.
- **Spec-Gen Invariants**: Any Cargo manifest linter or release automation checking `[patch]` MUST enforce: (1) `[patch]` entries appear strictly in the workspace root `Cargo.toml` (never in member manifests), (2) zero active `[patch]` sections remain in crates prepared for `cargo publish` (since downstream consumers ignore them), and (3) any override that adds or removes transitive dependencies uses `[patch]` rather than `.cargo/config.toml` `paths`.
