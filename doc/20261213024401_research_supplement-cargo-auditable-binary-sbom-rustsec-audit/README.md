# Research Supplement: `cargo-auditable` Binary SBOM Embedding & `cargo-audit` RustSec Scanning

- **Batch**: `21513-b90` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I115`-`I117`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement documents post-build Rust dependency auditing using **`cargo-auditable`** and **`cargo-audit`** against the **RustSec Advisory Database** (see [Supply chain attacks and Rust -- SSP-RS](https://ssp-rs.telecom-paris.fr/slides/lecture-11.pdf) and the `auditable-info` / `cargo-audit` ecosystem in [Debian Rust Packages](https://packages.debian.org/sid/rust/)). It explains why `Cargo.lock`-only scanning breaks down once compiled binaries ship, how `cargo auditable` embeds a compressed JSON dependency graph in a dedicated linker section, and how release gates verify shipped artifacts with `cargo audit bin`.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `cargo audit` on `Cargo.lock` vs `cargo audit bin` on Shipped Artifacts

- **Lockfile Scanning (`cargo audit`)**: Fetches the RustSec advisory database (`RustSec/advisory-db`) and statically checks crate versions in `Cargo.lock` for known security vulnerabilities (`RUSTSEC-*`), yanked crates, and unmaintained/unsound maintenance warnings.
- **The Post-Build Blind Spot**: Once a Rust binary is compiled, stripped, and deployed into a container image or customer host, `Cargo.lock` is no longer present. External SBOM files can drift out of sync with the actual binary or be lost during distribution.
- **Embedded Dependency Inventory (`cargo auditable`)**: Invoking `cargo auditable build --release` (or `cargo auditable install --locked`) wraps Cargo so that the resolved dependency tree -- crate names, exact versions, and dependency edges -- is serialized as **compressed JSON** and embedded into a dedicated non-loaded linker section inside the compiled ELF, Mach-O, or PE binary.
- **Binary Auditing (`cargo audit bin <path>`)**: Extracts the embedded dependency tree directly from the compiled executable (using the `auditable-info` / `auditable-serde` format) and evaluates it against the live RustSec advisory database with **no source tree or `Cargo.lock` required**.

### 2.2 Operational Benefits & Limits

- **Zero-Drift Artifact Provenance**: Because the dependency tree travels inside the binary itself (even across universal macOS slices and Linux ELF releases), vulnerability scanners in container registries or runtime fleets can inspect deployed binaries months after the build environment is gone.
- **Static Graph Caveats**: Just like `Cargo.lock` scanning, `cargo audit` / `cargo audit bin` evaluates crate-version membership rather than call-graph reachability -- it can report false positives for unused functions in a vulnerable crate, and it does **not** cover linked C/C++ system libraries outside the Cargo dependency graph.

## 3. Release-Pipeline & CI Guardrails

| Control                                                                | Mechanism                                                                                           | Risk Mitigated                                                                  |
| ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| Build release binaries with `cargo auditable build --release --locked` | Embeds compressed JSON dependency tree in dedicated linker section                                  | Unauditable production binaries after CI artifacts leave the build repo         |
| Gate releases with `cargo audit bin <artifact>`                        | Fails release if binary lacks embedded tree or matches active RustSec advisories                    | Shipping binaries built without auditable metadata or with newly disclosed CVEs |
| Track ignored advisories with review triggers in `.cargo/audit.toml`   | Pair every `ignore = ["RUSTSEC-..."]` entry with an explicit rationale and expiration/upgrade check | Stale permanent ignores hiding newly released patched versions                  |
| Complement with system/C-library SBOM scanning                         | Combine `cargo audit bin` with container/OS package scanners                                        | Blind spots in linked C/C++ `-sys` native libraries                             |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Supply Chain Attacks and Rust (cargo-audit & RustSec) -- SSP-RS](https://ssp-rs.telecom-paris.fr/slides/lecture-11.pdf)
- [Debian Rust Package Index (`cargo-audit`, `auditable-info`, `auditable-serde`)](https://packages.debian.org/sid/rust/)
- [droidsaw Release & `cargo-auditable` / `cargo audit bin` Workflow](https://github.com/droidsaw/droidsaw)
  | Control | Mechanism | Risk Mitigated |
  | --- | --- | --- |
  | Build release binaries with `cargo auditable build --release --locked` | Embeds compressed JSON dependency tree in dedicated linker section | Unauditable production binaries after CI artifacts leave the build repo |
  | Gate releases with `cargo audit bin <artifact>` | Fails release if binary lacks embedded tree or matches active RustSec advisories | Shipping binaries built without auditable metadata or with newly disclosed CVEs |
  | Track ignored advisories with review triggers in `.cargo/audit.toml` | Pair every `ignore = ["RUSTSEC-..."]` entry with an explicit rationale and expiration/upgrade check | Stale permanent ignores hiding newly released patched versions |
  | Complement with system/C-library SBOM scanning | Combine `cargo audit bin` with container/OS package scanners | Blind spots in linked C/C++ `-sys` native libraries |
