# Track I Supplement (I94-I96): Cargo [patch] Overriding Dependencies, SemVer Matching & Workspace-Root Rules

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, Packaging & Cargo Tooling) -- `I94`, `I95`, `I96`
- **Created**: 2026-12-12T18:40:00Z

## 1. Scope & Motivation

Developing bugfixes, testing unpublished minor releases, or unblocking
transitive dependency issues in Rust requires substituting a crate without
forking every intermediate manifest. Cargo's `[patch]` table injects local path
or Git checkouts directly into a target source (such as `crates-io` or a Git
URL) while preserving standard dependency resolution.

## 2. `[patch]` Resolution & SemVer Matching (`I94`)

| Mechanism              | Declared In                 | Graph Changes Allowed?                                    | Primary Use Case                                                                                             |
| ---------------------- | --------------------------- | --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| **`[patch.<source>]`** | Workspace-root `Cargo.toml` | Yes (may add/remove dependencies and bump versions)       | Testing bugfixes, unpublished minor/major versions, Git forks (`[patch.crates-io]`, `[patch."https://..."]`) |
| **`paths = [...]`**    | `.cargo/config.toml`        | **No** (dependency graph must match `Cargo.toml` exactly) | Temporary local quick fixes without touching `Cargo.toml`                                                    |
| **`[replace]`**        | Workspace-root `Cargo.toml` | Legacy / **deprecated**                                   | Superseded by `[patch]`; avoid in new manifests                                                              |

- **Source-Injection Semantics**: `[patch.crates-io]` does not blindly force
  every crate to use the override; it _adds_ the patched package to the
  `crates-io` source (replacing an identical version if it already exists).
- **SemVer Compatibility Required**: Cargo's greedy resolver only selects the
  patched crate if its `Cargo.toml` version satisfies the dependent's SemVer
  requirement (e.g., `uuid = "1.0"` matches `>=1.0.0, <2.0.0`). This lets a
  binary remain on `1.x` while another crate in the same workspace tests an
  unpublished `2.0.0` via `[patch.crates-io]`.

## 3. Workspace-Root & Transitive-Ignore Rules (`I95`)

- **Root Manifest Only**: Cargo _only_ reads `[patch]` (and `[replace]` /
  `[profile.*]`) from the `Cargo.toml` at the **root of the workspace**. Any
  `[patch]` table placed in a workspace member crate or inside a published
  transitive dependency is silently ignored.
- **Git vs Path Discovery**: When patching from a Git repository
  (`{ git = "..." }`), Cargo traverses the repository to locate the member
  crate matching the package name. For local `path` overrides
  (`{ path = "../crate-dir" }`), Cargo performs no traversal -- the path must
  point directly to the target crate's directory containing its `Cargo.toml`.

## 4. Operational Best Practices (`I96`)

- **Lockfile Hygiene**: Update `Cargo.lock` via `cargo update -p <crate>` after
  adding or removing a `[patch]` entry so CI builds (`--locked`) stay
  reproducible.
- **Transition from Local Path to Git**: During PR review, swap
  `{ path = "../local" }` to `{ git = "https://...", rev = "<sha>" }` so
  teammates and CI can build cleanly until the upstream release lands on
  crates.io, then remove the `[patch]` entry completely.
- **Watch for Unused-Patch Warnings**: If Cargo warns that a `[patch]` was not
  used, verify that the patched crate's package `version` satisfies the
  workspace's SemVer constraint and that the `[patch.<source>]` key matches the
  exact source URL or registry name.

## 5. Primary References

- The Cargo Book -- Overriding Dependencies (`[patch]`, `[replace]`, `paths` overrides):
  https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html
  | Mechanism | Declared In | Graph Changes Allowed? | Primary Use Case |
  | --- | --- | --- | --- |
  | **`[patch.<source>]`** | Workspace-root `Cargo.toml` | Yes (may add/remove dependencies and bump versions) | Testing bugfixes, unpublished minor/major versions, Git forks (`[patch.crates-io]`, `[patch."https://..."]`) |
  | **`paths = [...]`** | `.cargo/config.toml` | **No** (dependency graph must match `Cargo.toml` exactly) | Temporary local quick fixes without touching `Cargo.toml` |
  | **`[replace]`** | Workspace-root `Cargo.toml` | Legacy / **deprecated** | Superseded by `[patch]`; avoid in new manifests |
  every crate to use the override; it _adds_ the patched package to the
- **Root Manifest Only**: Cargo _only_ reads `[patch]` (and `[replace]` /
