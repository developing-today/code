# `cargo-auditable` 0.7.8 (`.dep-v0`, Wasm SBOM, Scanner Matrix) & `scipy-openblas32` 0.3.34.481.8 Provenance (Late 2026)

- **Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Series:** `research-library-lane3-b230-v1` (`Refs #20785`)
- **Researched:** 2027-01-01
- **Next refresh:** 2027-04-01
- **Status:** Starter draft / deep research note (follows up item queued in `research-library-lane3-b229-v1`; producer-complete, statically audited, `compiled_by_producer: false`)
- **Primary sources:**
  - [rust-secure-code/cargo-auditable repository](https://github.com/rust-secure-code/cargo-auditable)
  - [cargo-auditable releases (`v0.7.8`, Nov 25, 2026)](https://github.com/rust-secure-code/cargo-auditable/releases)
  - [openSUSE Factory `cargo-auditable-0.7.8~0-1.2.src.rpm`](https://build.opensuse.org/projects/openSUSE:Factory/packages/cargo-auditable/files/cargo-auditable.spec?expand=1)
  - [scipy-openblas32 on PyPI (`0.3.34.481.8`, Dec 24, 2026)](https://pypi.org/project/scipy-openblas32/)

## Scope & Core Claim

This note closes the `cargo-auditable 0.7.8` follow-up item queued in `research-library-lane3-b229-v1` and adds a late-December 2026 supply-chain check on `scipy-openblas32 0.3.34.481.8` Android/desktop wheels.

- **`cargo-auditable v0.7.8` (Nov 25, 2026, signed commit `74ae287`, GPG `B5690EEEBB952194`):** Dual-licensed **MIT OR Apache-2.0**, ships signed prebuilt tarballs/zips with SHA-256 sidecars across `aarch64-apple-darwin`, `x86_64-apple-darwin`, `aarch64-pc-windows-msvc`, `aarch64-unknown-linux-gnu`, and `aarch64-unknown-linux-musl` (23 release assets total). Already rolling into **openSUSE Factory** (Dec 8, 2026) and **SlackBuilds**, alongside existing **Ubuntu 26.04** and **Chainguard** container-wrapper adoption.
- **`scipy-openblas32 0.3.34.481.8` (Dec 24, 2026):** All **14 files** carry verified **PyPI Publish Attestation / PEP 740 provenance** (signed by GitHub Actions, logged to transparency log), including `android_24_arm64_v8a` (`5.2 MB`) and `android_24_x86_64` (`6.0 MB`).

## `cargo-auditable` Architecture & Reproducibility Contract

- **Wire format (`.dep-v0` linker section):** Zlib-compressed, **sorted JSON** matching the `cargo-auditable` schema, with **no timestamps** — explicitly designed so builds remain byte-for-byte reproducible across runs.
- **Zero-overhead embedded target handling:** On space-constrained microcontrollers, audit metadata stays in the firmware ELF artifact for offline scanning without being flashed to device ROM.
- **Cargo native SBOM precursor (nightly):** Supports `CARGO_BUILD_SBOM=true cargo +nightly auditable build -Z sbom --release` for more accurate dependency capture.
  - _Known gotcha:_ Switching between `-Z sbom` and non-`-Z sbom` builds in the same workspace requires `touch src/*` or `cargo clean` first due to a Cargo caching bug.
- **Drop-in wrapper semantics:** `cargo auditable` forwards all arguments directly to `cargo`, making it straightforward to enforce in Nix derivations or container wrappers (as Chainguard does).

### Ecosystem Scanner & Converter Matrix

| Tool              | Minimum Version | Capability                                                                         |
| ----------------- | --------------- | ---------------------------------------------------------------------------------- |
| `cargo audit`     | `v0.17.3+`      | Detect `.dep-v0` in binaries and report RustSec vulnerabilities                    |
| `trivy`           | `v0.31.0+`      | Scan binaries/containers for `.dep-v0` vulnerabilities                             |
| `grype`           | `v0.83.0+`      | Scan binaries and container images                                                 |
| `osv-scanner`     | `v2.0.1+`       | Read `.dep-v0` when scanning container images                                      |
| `syft`            | `v1.15.0+`      | Recover dependency list and convert formats (`--catalogers all` on older versions) |
| `blint`           | `v2.1.3+`       | Export embedded dependency list as CycloneDX                                       |
| `wasm-tools`      | `v1.227.0+`     | Recover metadata from WebAssembly modules (`wasm-tools metadata show`)             |
| `rust-audit-info` | current         | Dump embedded JSON dependency list directly                                        |
| `auditable2cdx`   | current         | Convert `.dep-v0` JSON to CycloneDX                                                |

## Cross-Platform, Wasm & Android Implications

- **WebAssembly:** Supported since `v0.6.3`, inspectable via `wasm-tools metadata show` (`v1.227.0+`). Useful for verifying exact crate versions inside shipped ROC Arcade or `id` web Wasm payloads before caching on Cloudflare/R2.
- **Android / OpenBLAS wheels:** `scipy-openblas32 0.3.34.481.8` (Dec 24, 2026) provides attested `android_24_arm64_v8a` (`5.2 MB`) and `android_24_x86_64` (`6.0 MB`) plus `musllinux_1_2` and `win_arm64` wheels — a clean provenance reference for any Python/CI pipeline touching Android BLAS binaries.
- **Linux/macOS/Windows static & dynamic binaries:** Prebuilt `cargo-auditable 0.7.8` binaries cover `gnu`, `musl`, `apple-darwin`, and `windows-msvc`, compatible with UPX smoke checks and glibc floor checks in release CI.

## Relevance to `developing-today/code` (`id`, `Fleet`, `Super`, `Roc`, `Nix`)

1. **Deterministic release SBOMs in Nix/CI:** Wrapping Rust release builds with `cargo-auditable 0.7.8` adds zero runtime bookkeeping and preserves reproducible builds because `.dep-v0` omits timestamps and sorts JSON keys.
2. **Defense-in-depth with `cargo-deny` / `cargo-vet`:** Complements pre-build policy checks (`cargo-deny`) with post-build verification (`osv-scanner` / `trivy` / `wasm-tools metadata show`) on shipped ELF, Mach-O, PE, and `.wasm` artifacts.
3. **Container SBOM attestation:** `docker buildx build --attest type=sbom` picks up `.dep-v0` automatically via BuildKit's Syft scanner for any `Fleet` Rust container image built with `cargo auditable`.

## Cross-Links (Sibling Articles in `languages-apps-runtimes/`)

- [Layered Rust Supply-Chain CI: `cargo-deny` 0.22.3, Selective `cargo-vet` & `cargo-auditable`](./layered-rust-supply-chain-ci-cargo-deny-0223-selective-cargo-vet-and-cargo-auditable-for-developing-today-code-2026.md)
- [Rust `musl` Static Linking, `mimalloc` & `cargo-auditable` Supply-Chain Builds](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md)
- [`cargo-deny` 0.21–0.22.3 & `cargo-vet` (2026): Expiry Waivers & Audit Feed Lag](./cargo-deny-021-to-0223-and-cargo-vet-2026-rust-supply-chain-expiry-waivers-audit-feed-lag-and-safe-io-limits-2026.md)
- [Eigen Dec 2026 Zen 5 BLAS/LAPACK Profile & `scipy-openblas32` 0.3.34 Android](./eigen-dec-2026-zen5-blas-lapack-quantitative-profile-dot-call-overhead-nrm2-gap-fortran-abi-and-scipy-openblas32-0334-android-2026.md)

## Follow-Up Queue Items

- Verify `cargo-auditable` `.dep-v0` section preservation across `llvm-strip` / `strip` flags and Android 16 KB page-alignment relinking for `id`.
- Track upstream Cargo RFC progress for stabilizing `-Z sbom` as a native replacement for `cargo-auditable`'s wrapper shim.
