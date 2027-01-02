# GNU Guix Lockfile Rust Packaging (2025 → Post-Dec 31, 2026 Cutoff): `cargo-inputs-from-lockfile`, `rust-sources` vs. `rust-crates`, Pre-Generated Binary Audits, & Contrast vs. Nix (`crane`, `importCargoLock`, `devenv`/`crate2nix`)

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`#20785`)
- **Primary Upstreams**: [GNU Guix — _A New Rust Packaging Model_](https://guix.gnu.org/en/blog/2025/a-new-rust-packaging-model/) (Jun 7, 2025; legacy `#:cargo-inputs` removal cutoff: **Dec 31, 2026**), [`NixOS/nixpkgs` Rust Framework Docs](https://github.com/NixOS/nixpkgs/blob/master/doc/languages-frameworks/rust.section.md), [Crane](https://ipetkov.dev/blog/introducing-crane/), & [`devenv` — _Closing the Nix Gap for Rust_](https://devenv.sh/blog/2025/08/22/closing-the-nix-gap-from-environments-to-packaged-applications-for-rust/) (Aug 22, 2025)
- **Status**: Living research note (producer-complete, statically audited).

---

## 1. Executive Summary

Both **GNU Guix** and **Nix** historically struggled with Rust's Cargo ecosystem: packaging every crate as a separate distro-level library derivation exploded merge conflicts, required excessive manual patching, and diverged from upstream `Cargo.lock` graphs. By **January 2027**, both ecosystems converged on **lockfile-driven, leaf-built application packaging**—with sharply different trade-offs:

1. **GNU Guix Completed Its Deprecation Window (Dec 31, 2026)**: Announced June 7, 2025, Guix replaced legacy `#:cargo-inputs` / `#:cargo-development-inputs` (marked for removal after **Dec 31, 2026**) with `guix import crate --lockfile` and **`cargo-inputs-from-lockfile`**, building Cargo workspaces only at application leaves while separating origin definitions (`rust-crates`) from heavily unbundled/patched libraries (`rust-sources`).
2. **Guix Explicitly Rejected Cargo-Less Builds (`antioxidant`)**: Although invoking `rustc` directly without Cargo would let Guix share compiled library artifacts, Guix concluded that fighting Cargo's ecosystem conventions required too much per-crate patching to sustain.
3. **Supply-Chain Audit Phase (`check-for-pregenerated-files`)**: Guix's updated `cargo-build-system` automatically scans every unpacked crate source tree for non-empty pre-generated binary files—a clean, low-cost hygiene pattern worth copying into **`developing-today/code`** Nix/CI checks.
4. **Nix Ecosystem Split (`importCargoLock` / `crane` / `devenv` `crate2nix`)**: Nix offers three production patterns—single-derivation `buildRustPackage` (`fetchCargoVendor` or `importCargoLock`), two-stage incremental **`crane`** (`buildDepsOnly` + leaf, our R2-cache default), and per-crate **`crate2nix`** (now wrapped behind `devenv`'s `languages.rust.import`).

---

## 2. Guix vs. Nix Rust Packaging Matrix (2025–2027)

| Dimension                   | GNU Guix (New Model, post-Dec 31, 2026)                                    | Nix `buildRustPackage` (`nixpkgs`)                                    | Nix `crane` (`0.21`–`0.24`)                  | Nix `devenv` / `crate2nix`                      |
| :-------------------------- | :------------------------------------------------------------------------- | :-------------------------------------------------------------------- | :------------------------------------------- | :---------------------------------------------- |
| **Lockfile Ingestion**      | `guix import crate --lockfile` + `cargo-inputs-from-lockfile`              | `fetchCargoVendor` (`cargoHash`) or `importCargoLock` (FOD per crate) | Automatic from `Cargo.lock`                  | Generates Nix expr from `cargo metadata`        |
| **Derivation Granularity**  | Source origins shared; builds occur at app **leaves**                      | 1 derivation (rebuilds all on any edit)                               | 2 derivations (`buildDepsOnly` + leaf)       | 1 derivation per crate (calls `rustc` directly) |
| **Build Orchestrator**      | Cargo (`cargo-build-system` + workspaces)                                  | Cargo (`cargoBuildHook`)                                              | Cargo (composable check/clippy/test steps)   | Direct `rustc` (bypasses Cargo)                 |
| **Special-Case Overrides**  | Separate `(gnu packages rust-sources)` module for unbundling C/native deps | `cargoPatches` / `postPatch` / `overrideAttrs`                        | Standard overrides + `cargoExtraArgs`        | Per-crate overrides in `Cargo.nix`              |
| **Binary Blob Audit**       | Built-in `check-for-pregenerated-files` phase                              | Not enabled by default                                                | Not enabled by default                       | Not enabled by default                          |
| **Git Dependency Handling** | Importer-managed definitions (`lookup-cargo-inputs`)                       | Requires explicit `outputHashes` in `cargoLock`                       | Supports `outputHashes` / `Cargo.lock`       | Handled during codegen                          |
| **Main Scaling Bottleneck** | Single centralized `rust-crates.scm` module causes git merge conflicts     | Full rebuild on every source tweak                                    | Rebuilds dep layer when `Cargo.lock` changes | Complex `build.rs` / feature edge cases         |

---

## 3. Deep Dive: GNU Guix's New Rust Model

From [Guix's announcement (Jun 7, 2025)](https://guix.gnu.org/en/blog/2025/a-new-rust-packaging-model/):

- **Two Hidden Library Modules**:
  - `(gnu packages rust-crates)`: Automatically imported crate origins keyed by identifier (`lookup-cargo-inputs`), storing full versions and **skipping existing definitions** so manual patches survive re-imports.
  - `(gnu packages rust-sources)`: Isolated module for crates requiring unbundling or build-system fixes around external C/system libraries.
- **External Channel Template**: Ships `etc/teams/rust/rust-crates.tmpl` so third-party Guix channels can reuse the same lockfile-import pattern without modifying upstream Guix.
- **Known Limitations Documented Upstream**:
  1. **Workspace dependencies** (Cargo workspaces referenced as deps) require manual intervention and are not handled automatically by `cargo-inputs-from-lockfile`.
  2. **Monolithic module merge contention**: Storing all crate origins in one file creates git merge conflicts, prompting upstream discussion of splitting `rust-crates` into a dedicated sync repository.

---

## 4. Deep Dive: Contrasting Nix Patterns (`importCargoLock`, `crane`, `devenv`)

- **`nixpkgs` `importCargoLock` vs. `fetchCargoVendor`**: Per [`nixpkgs` Rust docs](https://github.com/NixOS/nixpkgs/blob/master/doc/languages-frameworks/rust.section.md), `importCargoLock` avoids maintaining a single rotating `cargoHash` by turning each crate in `Cargo.lock` into its own fixed-output derivation (requiring explicit hashes only for git dependencies). Still, `buildRustPackage` builds app + dependencies in a single derivation—and cross-compiling `wasm32-unknown-unknown` typically requires overriding `buildPhase` with a custom toolchain overlay.
- **`crane`**: Splits dependency compilation (`buildDepsOnly`) from workspace source builds, clippy, and tests so all three reuse the same compiled dependency artifacts in parallel—ideal for CI paired with a Cloudflare R2 binary cache.
- **`devenv` `languages.rust.import` (Aug 22, 2025)**: Recognizes the developer UX friction between `crate2nix`, `cargo2nix`, `naersk`, and `crane` by standardizing `languages.rust.enable = true` (dev shell) + `config.rust.import ./app {}` (packaged app backed by `crate2nix`).

---

## 5. Sibling Research Links

- **Incremental Nix + R2 Rust Caching**: [`crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md`](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md) | [`nix-lix-and-cloudflare-r2-binary-cache-2026.md`](./nix-lix-and-cloudflare-r2-binary-cache-2026.md) | [`lix-293-to-296-bingsu-and-snix-rust-nix-2025-2026-capnproto-rpc-kj-async-oct-2026-daemon-security-floor-and-vs-cppnix-236-for-developing-today-code-and-r2-cache-2026.md`](./lix-293-to-296-bingsu-and-snix-rust-nix-2025-2026-capnproto-rpc-kj-async-oct-2026-daemon-security-floor-and-vs-cppnix-236-for-developing-today-code-and-r2-cache-2026.md)
- **Desktop & CLI Release Packaging**: [`crabnebula-cargo-packager-v0118-2025-2026-desktop-bundles-libfuse-free-appimage-macos-notarization-updater-and-vs-cargo-dist-for-id-and-launchpad-2026.md`](./crabnebula-cargo-packager-v0118-2025-2026-desktop-bundles-libfuse-free-appimage-macos-notarization-updater-and-vs-cargo-dist-for-id-and-launchpad-2026.md) | [`cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md`](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md)

---

## 6. Actionable Lessons for `developing-today/code` & Nix/R2

1. **Port `check-for-pregenerated-files` into Nix/CI**: Add a lightweight check step scanning vendored/unpacked third-party crate sources for unexpected non-empty binary blobs (`.so`, `.a`, `.dll`, `.exe`, precompiled `.wasm`), catching supply-chain bloat or Android 16 KB page-size hazards early.
2. **Stay on `crane` + R2 (Do Not Chase Cargo-Less `rustc` Graphs)**: Guix's rejection of `antioxidant` validates our choice to let Cargo orchestrate builds inside `crane` rather than fighting `build.rs` and feature unification with bespoke direct-`rustc` wrappers.
3. **Separate Unbundled Overrides Cleanly**: Mirror Guix's `rust-crates` vs. `rust-sources` split inside Nix flakes—keep auto-derived lockfile ingestion clean and isolate native-C unbundling patches (`openssl`, `sqlite`, `openblas`) in one audited module.

---

## 7. Primary Sources

- GNU Guix — _A New Rust Packaging Model_ (Jun 7, 2025): <https://guix.gnu.org/en/blog/2025/a-new-rust-packaging-model/>
- `NixOS/nixpkgs` Rust Framework Documentation: <https://github.com/NixOS/nixpkgs/blob/master/doc/languages-frameworks/rust.section.md>
- `devenv` — _Closing the Nix Gap for Rust_ (Aug 22, 2025): <https://devenv.sh/blog/2025/08/22/closing-the-nix-gap-from-environments-to-packaged-applications-for-rust/>
- _Introducing Crane_ (ipetkov.dev): <https://ipetkov.dev/blog/introducing-crane/>
