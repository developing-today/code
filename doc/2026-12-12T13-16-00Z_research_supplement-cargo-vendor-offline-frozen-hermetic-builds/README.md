# Track I Supplement (I79-I81): Cargo Vendoring (cargo vendor) & Offline/Frozen Hermetic Builds

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Rust/Cargo Toolchain, Build Systems & Packaging) -- `I79`, `I80`, `I81`
- **Created**: 2026-12-12T13:16:00Z

## 1. Scope & Motivation

Air-gapped build environments, distribution packagers, and reproducible release
pipelines cannot depend on live network access to `crates.io` or remote Git
hosts at compile time. Cargo provides `cargo vendor`, `[source]` replacement in
`.cargo/config.toml`, and the `--locked` / `--offline` / `--frozen` CLI flags
to materialize all crate dependencies locally and guarantee zero network I/O
and zero `Cargo.lock` drift during builds.

## 2. Vendoring Mechanics, Source Replacement & CLI Flags (`I79`)

| Feature / Flag                          | Behavior                                                                                                                     | Hermetic Build Role                                                                                        |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| **`cargo vendor [path]`**               | Copies all `crates.io` and Git dependencies into `<path>` and prints the `[source.*]` `.cargo/config.toml` snippet to stdout | Captures complete source tree for offline/air-gapped builds (`-s`/`--sync` adds extra workspace manifests) |
| **`--versioned-dirs`**                  | Forces every vendored crate directory to include its version suffix (not only disambiguated duplicates)                      | Produces cleaner VCS diffs and faster re-vendoring when only a subset of crates updates                    |
| **`[source.crates-io]` `replace-with`** | Redirects `crates-io` lookups to a `[source.<name>] directory = "vendor"` table                                              | Transparently resolves all `Cargo.lock` entries from the local vendor directory                            |
| **`--locked`**                          | Fails the build if `Cargo.lock` is missing or requires updates                                                               | Enforces exact lockfile reproducibility                                                                    |
| **`--offline`**                         | Prevents Cargo from accessing the network; uses local cache/vendor only                                                      | Verifies builds succeed without external connectivity                                                      |
| **`--frozen`**                          | Equivalent to `--locked --offline` combined                                                                                  | Standard CI/release gate guaranteeing both zero lockfile mutation and zero network access                  |

Critical Cargo invariants:

- **Read-Only Vendored Sources**: Cargo treats vendored crates as read-only
  (just like registry/Git caches) and does not track edits inside `vendor/`
  for incremental rebuilds. To modify a dependency, use `[patch]` or a `path`
  dependency instead of editing files inside `vendor/`.
- **Exact Subset Rule for Source Replacement**: A replacement source is not
  permitted to contain crates absent from the original source; source
  replacement is for mirroring/vendoring, not for private registries or
  dependency patching.

Primary references:

- The Cargo Book -- `cargo vendor` Command Reference: https://doc.rust-lang.org/cargo/commands/cargo-vendor.html
- The Cargo Book -- Source Replacement (`.cargo/config.toml` `[source]` & `replace-with`): https://doc.rust-lang.org/cargo/reference/source-replacement.html
- The Cargo Book -- Changelog (`--frozen` consistency across `--offline`/`--locked` commands): https://doc.rust-lang.org/cargo/CHANGELOG.html

## 3. Common Vendoring Pitfalls (`I80`)

- **Hand-Editing Files Inside `vendor/`**: Because Cargo treats vendored
  directories as immutable, local edits may be ignored by incremental builds
  or wiped on the next `cargo vendor` invocation (unless `--no-delete` is set).
- **Forgetting `--sync` for Multi-Manifest Repositories**: Running `cargo vendor`
  at the repo root only vendors the default workspace; auxiliary tools or
  excluded `Cargo.toml` manifests fail offline unless synced via `-s`.
- **Publishing or Querying a Registry While Source Replacement Is Active**:
  Commands that legitimately need the remote registry require explicit
  `--registry` to avoid ambiguity with replaced sources.

## 4. Hermetic Rust Build Guidelines for ID (`I81`)

1. **Gate Release & Air-Gapped Builds With `cargo build --frozen`**: Combine
   committed `Cargo.lock` with `--frozen` so builds fail immediately on either
   lockfile drift or accidental network fetches.
2. **Use `cargo vendor --versioned-dirs` When Checking In or Archiving Vendor
   Trees**: Pass `-s` for every auxiliary manifest and redirect the emitted
   `[source]` snippet into a dedicated CI config file (e.g., `.cargo/vendor-config.toml`).
3. **Never Patch Inside `vendor/`**: Express all local dependency overrides
   via `[patch.crates-io]` so Cargo tracks source changes and checksums cleanly.
   | Feature / Flag | Behavior | Hermetic Build Role |
   | --- | --- | --- |
   | **`cargo vendor [path]`** | Copies all `crates.io` and Git dependencies into `<path>` and prints the `[source.*]` `.cargo/config.toml` snippet to stdout | Captures complete source tree for offline/air-gapped builds (`-s`/`--sync` adds extra workspace manifests) |
   | **`--versioned-dirs`** | Forces every vendored crate directory to include its version suffix (not only disambiguated duplicates) | Produces cleaner VCS diffs and faster re-vendoring when only a subset of crates updates |
   | **`[source.crates-io]` `replace-with`** | Redirects `crates-io` lookups to a `[source.<name>] directory = "vendor"` table | Transparently resolves all `Cargo.lock` entries from the local vendor directory |
   | **`--locked`** | Fails the build if `Cargo.lock` is missing or requires updates | Enforces exact lockfile reproducibility |
   | **`--offline`** | Prevents Cargo from accessing the network; uses local cache/vendor only | Verifies builds succeed without external connectivity |
   | **`--frozen`** | Equivalent to `--locked --offline` combined | Standard CI/release gate guaranteeing both zero lockfile mutation and zero network access |
