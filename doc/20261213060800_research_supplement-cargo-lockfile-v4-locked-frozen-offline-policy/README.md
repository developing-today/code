# Research Supplement: `Cargo.lock` Reproducibility Policy & `--locked` / `--frozen` / `--offline`

- **Batch**: `21513-b97` (`code-producer-seat`)
- **Track / Cells**: Track I (`I124`-`I126`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Cargo lockfile lifecycle and deterministic build flags from [The Cargo Book: Cargo.toml vs Cargo.lock](https://doc.rust-lang.org/cargo/guide/cargo-toml-vs-cargo-lock.html), [The Cargo Book: FAQ (Why have Cargo.lock in version control?)](https://doc.rust-lang.org/cargo/faq.html), [Dependency Resolution](https://doc.rust-lang.org/cargo/reference/resolver.html), and [cargo fetch / Manifest Options](https://doc.rust-lang.org/cargo/commands/cargo-fetch.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Why Commit `Cargo.lock` vs Consumer Isolation

- **Purpose of `Cargo.lock`**: Records the exact dependency graph and crate versions resolved during a successful build, enabling deterministic builds across machines and time.
- **Version Control Benefits**: Committing `Cargo.lock` (the default for `cargo new`) ensures `git bisect` isolates code regressions rather than upstream dependency drift, keeps CI failures tied to new commits instead of external releases, and aligns local developer builds with CI.
- **Consumer Isolation**: A library's `Cargo.lock` does **not** affect downstream consumers of that library -- only `Cargo.toml` version requirements do. Meanwhile, `cargo install` resolves the latest compatible dependencies unless `--locked` is explicitly passed.

### 2.2 `--locked`, `--offline`, and `--frozen` Semantics

- **`--locked`**: Asserts that Cargo uses the exact dependencies and versions recorded in `Cargo.lock`. Cargo exits with an error if `Cargo.lock` is missing or if resolution would modify `Cargo.lock` (preventing silent lockfile drift when `Cargo.toml` changes).
- **`--offline`** (also `net.offline` in `.cargo/config.toml`): Prevents Cargo from accessing the network for any reason, restricting resolution to locally downloaded crates even if the local registry index lists newer versions.
- **`--frozen`**: Combines `--locked` and `--offline` -- requires both an up-to-date `Cargo.lock` and a pre-populated local cache (e.g., primed via `cargo fetch` or `cargo vendor`) with zero network access.

### 2.3 Deliberate Lockfile Maintenance

- Use `cargo update` (or `cargo update -p <pkg>`) to intentionally refresh locked versions, and `cargo generate-lockfile` to rebuild `Cargo.lock` from scratch.
- Because committing `Cargo.lock` can mask breakage against newly published SemVer-compatible dependencies, pair committed lockfiles with a scheduled CI job verifying latest dependencies.

## 3. Architecture & Operational Guardrails

| Hazard                                            | Root Cause                                                                                                   | Guardrail                                                                                       |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- |
| Silent lockfile drift in CI                       | Running `cargo test` or `cargo build` without `--locked` updates `Cargo.lock` in-memory on manifest mismatch | Require `--locked` (or `--frozen` in hermetic/offline builds) on all release and PR CI commands |
| Non-reproducible CLI installs                     | Users run `cargo install <crate>` without `--locked`, picking up newer transitive releases                   | Document and enforce `cargo install --locked` for published binaries                            |
| Broken downstream builds hidden by stale lockfile | Library commits `Cargo.lock` without testing fresh dependency resolution                                     | Run a periodic CI job that resolves fresh dependencies alongside locked PR builds               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Cargo.toml vs Cargo.lock -- The Cargo Book](https://doc.rust-lang.org/cargo/guide/cargo-toml-vs-cargo-lock.html)
- [FAQ: Why have Cargo.lock in version control? -- The Cargo Book](https://doc.rust-lang.org/cargo/faq.html)
- [Dependency Resolution -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/resolver.html)
- [cargo fetch & Manifest Options -- The Cargo Book](https://doc.rust-lang.org/cargo/commands/cargo-fetch.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent lockfile drift in CI | Running `cargo test` or `cargo build` without `--locked` updates `Cargo.lock` in-memory on manifest mismatch | Require `--locked` (or `--frozen` in hermetic/offline builds) on all release and PR CI commands |
  | Non-reproducible CLI installs | Users run `cargo install <crate>` without `--locked`, picking up newer transitive releases | Document and enforce `cargo install --locked` for published binaries |
  | Broken downstream builds hidden by stale lockfile | Library commits `Cargo.lock` without testing fresh dependency resolution | Run a periodic CI job that resolves fresh dependencies alongside locked PR builds |
