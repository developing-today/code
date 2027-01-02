# `jdx/packslip` v1 (`v1.12.0`, Dec 2026): Signed Release Manifests, Sigstore OIDC & Private Roots, Signer Continuity, Declarative Agent Skills, and Fit vs. `aqua`, `cargo-binstall`, `cargo-dist`, `DotSlash`, and Nix + R2 for `developing-today/code`

- **Catalog Lane**: `doc/living/research-catalog/languages-apps-runtimes/`
- **Date**: `2026-12-31`
- **Status**: Living reference (`r2`, strictly additive)
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [`jdx/packslip` Repository (GitHub, Dec 29, 2026)](https://github.com/jdx/packslip)
  - [`packslip` Version 1 Specification (`docs/spec/packslip.md`, GitHub)](https://github.com/jdx/packslip/blob/main/docs/spec/packslip.md)
  - [`jdx/packslip` Releases (`v1.12.0`, Dec 7, 2026)](https://github.com/jdx/packslip/releases)
  - [`jdx/packslip` Security Policy & Scope (`SECURITY.md`, GitHub)](https://github.com/jdx/packslip/security)
  - [`packslip.dev` Portal](https://packslip.dev/)
  - [Introducing `packslip` — Jeff Dickey (`@jdx`, Sep 5, 2026)](https://jdx.dev/posts/2026-09-05-introducing-packslip/)
  - [`packslip` Backend Reference (`mise-en-place`, Dec 7, 2026)](https://mise.jdx.dev/dev-tools/backends/packslip.html)
  - [`suzuki-shunsuke/go-release-workflow` (`packslip: true` integration, GitHub)](https://github.com/suzuki-shunsuke/go-release-workflow)

---

## 1. Executive Summary

[`jdx/packslip`](https://github.com/jdx/packslip) is an MIT-licensed, version-1-frozen signed release manifest format jointly authored by **Jeff Dickey (`@jdx`)**, creator of `mise`, and **Shunsuke Suzuki (`@suzuki-shunsuke`)**, creator of `aqua` ([Introducing `packslip`](https://jdx.dev/posts/2026-09-05-introducing-packslip/); [`packslip.dev`](https://packslip.dev/)). Instead of forcing every package manager, installer, or curated registry to reverse-engineer vendor archive filenames, nested executable paths, and bespoke checksum/signature layouts, a publisher emits a single **Sigstore bundle (v0.3)**—`packslip.sigstore.json`—alongside its release artifacts ([`docs/spec/packslip.md`](https://github.com/jdx/packslip/blob/main/docs/spec/packslip.md)).

Inside the bundle sits a DSSE envelope (`application/vnd.in-toto+json`) wrapping an in-toto v1 statement with one of two frozen predicate types:

- `https://packslip.dev/release/v1` — describes one release: its SemVer 2.0.0 version, per-platform artifacts (`os`, `arch`, `libc`, `variant`, `format`, `size`, `bin[]`, `requires`, `provenance[]`), SHA-256 (and optional SHA-512) subjects, and versioned **resources** (shell completions, man pages, `usage` CLI specs, **Agent Skills**, CycloneDX/SPDX SBOMs, and desktop/macOS `.app` integration).
- `https://packslip.dev/releases/v1` — describes a signed, TUF-inspired **release list** with `expires_at`, monotonic `sequence`, `latest` recommendation, `status: "yanked"` withdrawals, `security: true` flags (allowing consumers to shorten `minimum_release_age`), and optional third-party **stamper** or **repackager** `evidence[]` ([`docs/spec/packslip.md`](https://github.com/jdx/packslip/blob/main/docs/spec/packslip.md)).

By December 2026 (`v1.12.0`), the reference repository ships a unified-version Rust library crate, CLI (`packslip install`, `packslip verify`, `packslip create`, `packslip releases`, `packslip pin`, `packslip show`, `packslip schema`), npm package, Go module (`github.com/jdx/packslip/go`), container image (`ghcr.io/jdx/packslip`), committable zero-dependency JS verifier (`verifier/packslip-verify.mjs`), conformance test vectors, and two composite GitHub Actions (`jdx/packslip@v1` and `jdx/packslip/releases`) ([`SECURITY.md`](https://github.com/jdx/packslip/security); [Releases](https://github.com/jdx/packslip/releases)). In `mise`, `packslip:` is now a Tier 1 backend preferred over `aqua:` and `github:` for tools that publish a signed manifest ([Introducing `packslip`](https://jdx.dev/posts/2026-09-05-introducing-packslip/); [`mise` `packslip` backend](https://mise.jdx.dev/dev-tools/backends/packslip.html)).

For `developing-today/code`, `packslip` v1 fills a sharp architectural gap between **developer CLI / internal tool distribution** and our **Nix/Lix + Cloudflare R2 binary cache** ([`nix-lix-and-cloudflare-r2-binary-cache-2026.md`](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)): it gives us a zero-registry, cryptographically pinned way to distribute standalone Rust/Zig/Roc CLI binaries (and version-locked coding-agent `SKILL.md` directories) to non-Nix hosts, CI runners, and `mise`-managed workstations without `curl | sh` or custom filename-matching templates.

---

## 2. Protocol & Cryptographic Architecture (`release/v1` and `releases/v1`)

### 2.1 Sigstore Bundle v0.3 Envelope & Two Signing Schemes

Every `packslip` artifact is a **Sigstore bundle (v0.3)** carrying a DSSE envelope with payload type `application/vnd.in-toto+json` and verification material (a Fulcio short-lived X.509 certificate or public-key hint, plus a Rekor transparency log entry) ([`docs/spec/packslip.md`](https://github.com/jdx/packslip/blob/main/docs/spec/packslip.md)). Consumers **must not** canonicalize the JSON before verifying the DSSE signature over the exact payload bytes.

Two closed-vocabulary `predicate.identity.scheme` modes are defined:

| Scheme          | Signing Credential                                                 | Consumer Trust Anchor                                           | Transparency Log                                                                                                      |
| --------------- | ------------------------------------------------------------------ | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `sigstore-oidc` | CI job OIDC token (GitHub Actions, GitLab CI, etc.) -> Fulcio cert | Expected identity + issuer (or `ps1_` signer fingerprint)       | Required (Rekor v1; public-good or private `--signing-config` in `v1.12.0`)                                           |
| `sigstore-key`  | Long-lived Ed25519 key (`packslip keygen`)                         | Pinned minisign-format public key (never the bundle's key hint) | Required by default; `--no-log` permitted only for air-gapped releases if consumer explicitly sets `--allow-unlogged` |

Keyless signing (`sigstore-oidc`) is preferred whenever ambient CI OIDC is available. In `v1.12.0` (Dec 7, 2026), `packslip create --signing-config` and `packslip releases --signing-config` added support for **private Sigstore instances** (matching `mise`'s `trusted_root` tool option), allowing private repositories to use keyless OIDC signing without leaking internal repository names into the public Rekor log—while still refusing configs that omit a transparency log entirely ([Releases `v1.12.0`](https://github.com/jdx/packslip/releases); [`mise` `packslip` backend](https://mise.jdx.dev/dev-tools/backends/packslip.html)).

For `sigstore-key`, `v1.12.0` (`#305`) closed a subtle minisign continuity edge case: because minisign's 8-byte key ID is chosen randomly rather than derived from the Ed25519 public key, `packslip install` now records a **full public-key fingerprint** alongside the key ID so a replacement key reusing the same 16-hex-digit `key_id` is caught as a trust change requiring explicit `--accept-trust-change=<id>` approval ([Releases `v1.12.0`](https://github.com/jdx/packslip/releases)).

### 2.2 Forge Repository IDs, Renames, Workflow Pinning & `ps1_` Fingerprints

`packslip` solves the classic GitHub/GitLab repository takeover problem ("repo-jacking" after rename or deletion) by binding identity to Fulcio's **Source Repository Identifier** certificate extension (`OID 1.3.6.1.4.1.57264.1.15`, carrying GitHub `repository_id` or GitLab `project_id`) rather than relying solely on repository name strings ([`docs/spec/packslip.md`](https://github.com/jdx/packslip/blob/main/docs/spec/packslip.md)):

- **Renames & transfers survive automatically**: When `github.com/jdx/rtx` becomes `github.com/jdx/mise`, `repository_id` is unchanged, so pinned consumers accept releases signed under the new name and warn once. Conversely, a newly created repository squatting on the old name has a different `repository_id` and is **refused**.
- **Owner IDs are intentionally excluded**: Fulcio's owner extensions (`1.3.6.1.4.1.57264.1.16` / `.17`) are not pinned because only the current owner can transfer a repository.
- **Monorepo subpaths**: On GitHub, multi-tool repos use subpaths like `github.com/oxc-project/oxc/oxlint` with distinct bundles (`packslip.oxlint.sigstore.json`, `/` replaced by `-`), while sharing the repository's single identity pin. Consumers select bundles by inspecting the signed `predicate.project` rather than trusting asset filenames.
- **Workflow pinning (`pin_workflow`)**: By default (`pin_workflow: true`), consumers remember the signing workflow's repository-relative path (stripping the `@refs/tags/...` suffix) and refuse releases signed by a different workflow file—or by a reusable workflow from another repository—until a human approves the change. Vendors can opt into repository-only pinning via `pin_workflow: false` (`--no-pin-workflow`), but transitioning from `true` to `false` on an already-pinned consumer is treated as a trust reduction requiring explicit human approval.
- **Pre-TOFU `ps1_` signer fingerprints**: To eliminate Trust-On-First-Use (TOFU) exposure, projects can publish a compact 30-character fingerprint:

  ```text
  ps1_<26 lowercase RFC-4648 base32 chars of first 128 bits of SHA-256("packslip-signer-v1" || 0x00 || issuer || 0x00 || repository_id)>
  ```

  For example, `github.com/jdx/hk` (GitHub repo ID `922514152`) hashes to `ps1_snirenkjwr7m5ozgcufameodnm`, letting Dockerfiles, CI scripts, and `packslip install --pin` verify repository identity before the very first download ([`docs/spec/packslip.md`](https://github.com/jdx/packslip/blob/main/docs/spec/packslip.md); [`packslip.dev`](https://packslip.dev/)).

### 2.3 Artifact Selection, Host ABI Requirements & Deterministic Failure Rules

`packslip` replaces heuristic filename scoring (which historically broke Alpine `musl` users in `aqua`/`github` backends when upstream naming changed) with explicit Rust-triple-aligned tokens ([Introducing `packslip`](https://jdx.dev/posts/2026-09-05-introducing-packslip/); [`docs/spec/packslip.md`](https://github.com/jdx/packslip/blob/main/docs/spec/packslip.md)):

- **Platform tokens**: `os` (`linux`, `darwin`, `windows`, `freebsd`, `netbsd`, `openbsd`, `illumos`, `android`, `ios`), `arch` (`x86_64`, `aarch64`, `armv7`, `armv6`, `riscv64`, `i686`, `powerpc64le`, `s390x`, `loongarch64`), `libc` (`gnu`, `musl`), `variant` (`fips`, `baseline`, `debug`, `installer`, `source`, `softfloat`, `5-hardfloat`, CPU microarchitecture levels like `v3` or `v8.2-lse`), and `format` (archives `tar.xz`/`tar.zst`/`tar.gz`/`zip`/`7z`, single compressed executables `gz`/`xz`/`zst`/`bz2`, installers `deb`/`rpm`/`dmg`/`pkg`/`msi`/`msix`/`exe`/`appimage`, or `raw`).
- **6-step deterministic selection**: (1) host match (fallbacks like `gnu` -> `musl` or macOS `aarch64` -> `x86_64` Rosetta only if zero direct matches pass); (2) exact `variant` match; (3) supported `format`; (4) highest specificity (count of `os`, `arch`, `libc` fields); (5) consumer format preference (`tar.xz`, `tar.zst`, `tar.gz`, ...); (6) **refuse unresolved ties** rather than guessing.
- **Pre-download host ABI & dependency checks (`requires`)**: `packslip create` inspects executables listed in `bin[]` to populate `requires.libs[]` (ELF sonames like `libssl.so.3`, Windows DLLs like `vcruntime140.dll`, macOS dylibs, excluding standard libc/loader/rpath-bundled libs), alongside `os_min`, `glibc_min`, and `requires.bin[]` (`{ name, min? }`). Consumers **refuse** installation when a required shared library, `glibc_min`, or `os_min` fails (preventing broken installs), while **warning** on missing `requires.bin` commands or unprobed versions. Crucially, `requires` never silently breaks artifact selection ties.

### 2.4 Versioned Resources, `usage` Specs & Declarative Agent Skills

A standout feature of `packslip` v1 is first-class `resources[]` attached to each release, resolved by `(scope specificity -> source priority: archive > asset > repo > cli-spec-generated > exec)`:

- **Shell completions & `cli-spec` (`usage`)**: Static completion files or machine-readable [`usage`](https://jdx.dev/posts/2026-09-05-introducing-packslip/) KDL specs let `mise` install a tiny shell stub that dynamically serves completions matching the **exact tool version active in the current working directory**—without executing vendor code at install time.
- **Agent Skills (`kind: "skill"`)**: A release can declare Agent Skills directories (`SKILL.md` + referenced files) via `archive`, `asset`, `repo` (cryptographically pinned to `predicate.source.commit`), or `exec`. In `mise`, skills download into the tool's versioned install directory by default, while linking them into `.agents/skills` (`mise skills sync --dir .agents/skills`) is **explicitly opt-in** because verified provenance proves _who_ wrote the skill, not that its prompt instructions are safe for your repo ([Introducing `packslip`](https://jdx.dev/posts/2026-09-05-introducing-packslip/)).
- **SBOMs & Desktop Integration**: `sbom` (`cyclonedx` or `spdx`, strictly forbidding `exec` sources so every SBOM is digest- or commit-pinned), `man`, `desktop`, `icon` (keyed by hicolor size directory), and macOS `app` bundles.

### 2.5 Discovery, TUF-Style Release Lists, Stampers & Explicit Trust Boundaries

- **Discovery**: GitHub projects work zero-config via the GitHub Releases API (deriving SemVer from tags like `v1.2.3`, `oxlint_v1.0.0`, `cli/v1.9.4`, then refusing if the signed `predicate.version` disagrees). An optional **supplementary list** at `.well-known/packslip.json` (or `.well-known/packslip/<subpath>.json`) on the default branch adds signed `status: "yanked"` withdrawals (critical for immutable GitHub releases), `security: true` markers, `latest` recommendations, and non-standard tag mappings. Once a consumer accepts a supplementary list, a later missing list is a hard error to prevent silent withdrawal-stripping. Domain projects (and any non-GitHub/GitLab host) **must** publish a signed release list at `https://<host>/.well-known/packslip.json` (or `/<path>.json`). GitLab has no built-in discovery in v1 and requires a trusted list or explicit consumer config.
- **Freshness & rollback protection**: Release lists embed `expires_at` and a monotonic `sequence` counter (borrowed from TUF's timestamp role), plus `subject[]` SHA-256 digests pinning each listed `packslip.sigstore.json` bundle.
- **No-downgrade enforcement (Consumer Rule 3)**: Consumers must refuse—pending human approval—any transition from `sigstore-oidc` to `sigstore-key`, any signer/workflow change, any drop from `attested_by: "vendor"` to `"repackager"`, or any per-build reduction in `provenance[]` URL counts.
- **Stampers & Repackagers**: Organizations, mirrors, or registries can publish signed stamping lists at `https://registry.example/.well-known/packslip/<vendor-project>.json` with `evidence[]` (`vendor-packslip`, `github-attestation`, `provenance-verified`, `scan`, `apt-release-gpg`, `pkgbuild-checksums`, etc.). Configured stampers act as an **admission gate** without needing to maintain per-tool install recipes, while vendor withdrawals still override any stamp.
- **Explicit security boundary**: Both the spec and `mise` docs emphasize that `packslip` proves **who signed the manifest and byte integrity**, _not_ software safety or SLSA build level. `provenance[]` URLs are recorded and protected against silent stripping, but neither `packslip verify` nor `mise` fetches or verifies SLSA provenance automatically ([`docs/spec/packslip.md`](https://github.com/jdx/packslip/blob/main/docs/spec/packslip.md); [`mise` `packslip` backend](https://mise.jdx.dev/dev-tools/backends/packslip.html)).

---

## 3. Comparative Matrix: `packslip` v1 vs. Adjacent Binary Distribution Systems

| Dimension                                | `jdx/packslip` v1 (`v1.12.0`)                                                                                  | `aqua` Registry + CLI                                       | `cargo-binstall` (`1.29`–`1.31`)                     | `cargo-dist` (`0.29`–`0.34`)                              | Meta `DotSlash` (`0.5.9`)                                       | Nix / Lix + Cloudflare R2                                            |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- | ---------------------------------------------------- | --------------------------------------------------------- | --------------------------------------------------------------- | -------------------------------------------------------------------- |
| **Primary Artifact**                     | Signed `packslip.sigstore.json` beside vendor archives                                                         | Centralized YAML registry + templates                       | Rust crate metadata (`Cargo.toml`) + GitHub releases | CI-generated archives + installers + `dist-manifest.json` | Checked-in JSON executable launcher (`#!/usr/bin/env dotslash`) | Full closure NARs + `.narinfo` in R2 binary cache                    |
| **Who Owns Metadata**                    | Upstream vendor (signed at release time)                                                                       | Central registry maintainers (PRs/overrides)                | Crate author + binstall heuristics                   | Upstream vendor (build-time CI)                           | Consumer repo (pinned in Git)                                   | Nix derivation / flake (`flake.lock`)                                |
| **Crypto / Trust Model**                 | Sigstore OIDC (Fulcio+Rekor, public or private) or minisign Ed25519; repo-ID + workflow continuity; `ps1_` pin | Cosign / SLSA / minisign / checksums (per-recipe opt-in)    | GitHub attestations, Sigstore/PQ signing, TUF roots  | GitHub attestations / checksums                           | Exact SHA-256 / BLAKE3 hash per platform in Git                 | Nix store Ed25519 narinfo signatures + content/input-addressed store |
| **Rollback / Yank Support**              | Signed `releases/v1` (`sequence`, `expires_at`, `yanked`, `security`)                                          | Registry policy / `minimum_release_age`                     | Crates.io yank status                                | None built-in                                             | Git revert of DotSlash file                                     | Git revert of `flake.lock`                                           |
| **Host ABI / Lib Probing**               | Pre-download `requires` (`glibc_min`, `os_min`, ELF/DLL/dylib `libs[]`)                                        | Static template rules                                       | Runtime `glibc` probing (up to `2.36`+)              | Build-time linkage auditing (`dist`)                      | None (relies on static/compatible binaries)                     | Hermetic closure (exact glibc/libs in `/nix/store`)                  |
| **Extras (Completions / Skills / SBOM)** | First-class signed `resources[]` (`usage`, completions, man, Agent Skills, SBOM, desktop)                      | None native                                                 | None native                                          | Installers / man pages                                    | None (single executable)                                        | Derivation outputs (`man`, shell hooks, `devShell`)                  |
| **Scope Limit**                          | Requires SemVer 2.0.0; does not build from source or manage full system closures                               | Handles non-SemVer & legacy vendors without upstream buy-in | Rust/Cargo CLI ecosystem focus                       | Rust/C/JS release automation                              | Single-file launcher; requires CAS/HTTP hosting                 | Requires Nix/Lix/Snix store on host                                  |

See sibling deep dives for full context on each alternative:

- [`mise` 2026.12 & `jdix` Nix source builds](./mise-202612-dec-2026-jdix-nix-source-builds-static-shims-monorepo-affected-lockfile-attribution-and-vs-nix-flakes-buck2-for-developing-today-code-2026.md)
- [`cargo-binstall` 1.29–1.31](./cargo-binstall-129-to-131-dec-2026-post-quantum-signing-github-attestations-tuf-zip-hardening-glibc236-probing-and-vs-dotslash-mise-nix-r2-for-developing-today-code-2026.md)
- [`cargo-dist` 0.29–0.34](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md)
- [Meta `DotSlash` 0.5.9](./meta-dotslash-059-2025-2026-rust-shebang-executable-launcher-blake3-sha256-cas-providers-macos-universal-rosetta-and-vs-mise-cargo-binstall-nix-r2-for-developing-today-code-2026.md)
- [Snix Rust Nix evaluator & `castore`](./snix-2025-to-2026-rust-nix-evaluator-castore-merkle-blobstore-nar-bridge-fuse-virtiofs-and-vs-lix-cppnix-for-r2-cache-fleet-and-launchpad-2026.md)
- [Nix/Lix & Cloudflare R2 binary cache](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)

---

## 4. Concrete Recommendations & Architecture Fit for `developing-today/code`

1. **Keep Nix/Lix + Cloudflare R2 as the canonical hermetic build/closure layer, and adopt `packslip` v1 for standalone CLI distribution and `mise` consumption**:
   - Nix closures guarantee hermetic dynamic library resolution and reproducible multi-language builds across `id`, `fleet`, `super`, `atlas`, and `launchpad`. `packslip` does not replace Nix; rather, it eliminates `curl | sh` and brittle custom install scripts when shipping standalone `developing-today/code` CLIs to macOS/Windows/Linux workstations or CI jobs that only have `mise` or `packslip install`.
2. **Use the split-job GitHub Actions pattern (`contents: read` for signing, separate job for release upload)**:
   - Follow [`jdx/packslip`'s security warning](https://github.com/jdx/packslip) (and [`suzuki-shunsuke/go-release-workflow`](https://github.com/suzuki-shunsuke/go-release-workflow)): run `jdx/packslip@v1` in a job with `contents: read`, `id-token: write`, and `attestations: write`, then pass `packslip.sigstore.json` as a workflow artifact to a separate release-upload job so the signing action never holds `contents: write`.
3. **Publish monorepo subpaths (`packslip.<tool>.sigstore.json`) + `ps1_` signer fingerprint**:
   - Because `developing-today/code` is a monorepo, each released tool can publish its own subpath (`github.com/developing-today/code/<tool>`) under one shared `ps1_` signer fingerprint documented in our README and pinned in CI/Dockerfiles (`packslip install ... --pin ps1_...`).
4. **Ship version-pinned Agent Skills (`kind: "skill"`) via `repo:` source—with opt-in review**:
   - Packaging tool-specific `SKILL.md` directories in `packslip` `resources[]` pinned to `source.commit` ensures coding agents always see instructions matching the exact installed CLI version. Keep `mise` `auto_sync = false` in security-sensitive repos so skill diffs are reviewed in Git PRs alongside `mise.lock` bumps.
5. **Leverage `packslip` Rust crate + private Sigstore (`--signing-config`) if internal/private CLIs emerge**:
   - For private repos or self-hosted R2 domain releases (`https://dl.developing.today/.well-known/packslip.json`), `v1.12.0`'s `--signing-config` + `mise`'s `trusted_root` allows keyless OIDC signing against a private Sigstore instance without exposing internal repo names in public Rekor, while `mise.lock` commits per-platform checksums, signers, and forge repository IDs across teammates.
6. **Remember the SLSA provenance boundary**:
   - Because `packslip verify` and `mise` check provenance _presence/non-downgrade_ without fetching or validating SLSA attestations, high-assurance CI gates in `developing-today/code` should still pair `packslip verify` with `gh attestation verify` (or `cosign verify-attestation`) when verifying upstream build provenance.

---

## 5. Implementation Checklist & Proposed Follow-Up Issue Spec

- [ ] **Pilot `packslip` v1 on one standalone Rust CLI release** in `developing-today/code` using the split-job GitHub Actions pattern (`contents: read` signing job -> separate upload job).
- [ ] **Record and publish the `developing-today/code` `ps1_` signer fingerprint** (`packslip pin`) in release docs and container build scripts.
- [ ] **Evaluate `mise.lock` + `packslip:` backend** for upstream tools already publishing packslips (e.g., `jdx/hk`, `jdx/fnox`, `jdx/mise`) in developer workstations, keeping `[settings.skills] auto_sync = false` by default.
- [ ] **Verify `requires.libs[]` output** from `packslip create` on Linux `gnu` vs. `musl` builds to catch unintended dynamic library linkage regressions early (complementing `cargo-dist` ABI auditing).

### Proposed GitHub Issue Spec (Ready to File)

- **Title**: `ci(release): pilot jdx/packslip v1 signed release bundles (split-job OIDC) for standalone CLI releases`
- **Labels**: `enhancement`, `security`, `release`, `research-catalog`
- **Body Summary**: Adopt `jdx/packslip@v1` in a split-job GitHub Actions release pipeline (`contents: read` + `id-token: write` + `attestations: write` for signing; separate job for release upload) to emit `packslip.<tool>.sigstore.json` alongside standalone CLI archives, publish the repo's `ps1_` signer fingerprint, attach `usage` CLI specs / versioned Agent Skills via `repo:` resources pinned to `source.commit`, and verify with `packslip verify` + `mise lock` (`Refs #20785`).
