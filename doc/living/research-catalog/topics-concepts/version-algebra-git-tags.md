# Version Algebra & Git-Tag Release Authority

- **Status:** `Researched (Deep — Refreshed)`
- **Category:** `topic-concept`
- **Lane:** `lane3-languages-apps-runtimes`
- **Tracking Issue(s):** `#25896`, `#25899`, `#25900`, `#20785`
- **Related Entries:** [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md), [`testing-doctrine-pbt-mbt.md`](../crosscutting/testing-doctrine-pbt-mbt.md), [`signed-validators-offline-audit.md`](signed-validators-offline-audit.md), [`zig-build-system-cross-compilation-c-abi.md`](../software-tools/zig-build-system-cross-compilation-c-abi.md)
- **Last Researched:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

Formalizes version derivation using Git tags as the sole system of record across three domains: **repo**, **unit** (`<unit>/vX.Y.Z`), and **build-feature** prerelease/metadata strings. This refresh extends the active baseline with supply-chain provenance (SLSA v1.0, Sigstore keyless signing), package-manager tag resolution semantics (Cargo/Nix/Zig), and failure modes when tags are treated as mutable pointers rather than attested digests.

## 2. Architecture, Mechanics & Specification

- **Repo vs. Unit Tag Algebra (Repo Normative):**
  - Full deploy -> repo minor bump; standard deploy -> repo patch bump.
  - Per-unit bumps derived from changes since the unit's last attested tag; refuses non-exact-next versions.
  - Deterministic prerelease/build metadata field order (`branch`, `g<sha>`, `actor`, `datetime`, Actions `run`/`attempt`, `dirty`).
  - Tag push acts as the concurrency commit point (no mutable local counters).
- **SLSA v1.0 Provenance Model (Verified):** SLSA v1.0 separates provenance into `buildDefinition` (`buildType`, `externalParameters`, `internalParameters`, `resolvedDependencies`) and `runDetails` (`builder`, `metadata`, `byproducts`). Untrusted caller inputs belong in `externalParameters` and must be verified downstream; minimizing parameters by committing build configuration alongside source code ensures verifying the source commit automatically verifies compiler/build flags ([SLSA v1.0 Provenance Spec](https://slsa.dev/spec/v1.0/provenance)).
- **Sigstore Keyless Signing + Transparency Log (Verified):** Sigstore (`cosign` / `gitsign`) binds a short-lived X.509 certificate to an OIDC workload identity (e.g., GitHub Actions workflow ref) and logs the signature in a public transparency log (Rekor). Critically, **signing proves who built an artifact; SLSA provenance proves how and from what inputs**—shipping signatures without provenance verification leaves a compromised-pipeline blind spot ([SLSA + Sigstore Verified Builds Guide](https://guptadeepak.com/guides/verified-builds-slsa-sigstore/)).

## 3. Design Trade-offs & Ecosystem Semantics

| System                                 | Tag / Version Authority                                           | Strengths                                                      | Limits / Failure Modes                                                                                                                                        |
| -------------------------------------- | ----------------------------------------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Git-Tag Version Algebra (`#25900`)** | Atomic Git ref creation (`<unit>/vX.Y.Z`)                         | Auditable, race-free, zero external DB                         | Tags are mutable if force-push/delete is permitted; needs branch/tag rulesets                                                                                 |
| **Cargo Git Dependencies**             | Exact tag/rev pin only (no SemVer range resolution over Git tags) | Deterministic once `Cargo.lock` pins commit SHA                | `cargo update` will not auto-bump across SemVer Git tags ([Cargo Git Tags](https://stackoverflow.com/questions/58439739/does-cargo-use-semver-with-git-tags)) |
| **Changesets / Release Please**        | PR-driven version files + GitHub Releases                         | Ergonomic monorepo changelog automation                        | Dual source of truth between manifest files and Git tags                                                                                                      |
| **SLSA v1.0 + Sigstore**               | Digest-addressed artifacts + signed in-toto provenance            | Tamper-evident supply chain; admission-time policy enforcement | Verification inside the producing pipeline proves nothing; must verify at admission/deploy                                                                    |

## 4. Failure Modes & Security Hazards

1. **Tag Mutability & Replay (Verified):** A Git tag or container tag is a mutable pointer unless protected by immutable tag rulesets and verified by **commit/artifact digest**. Production admission policies should resolve artifacts by SHA digest and verify that the attestation's source ref matches a protected tag or branch ([SLSA + Sigstore Guide](https://guptadeepak.com/guides/verified-builds-slsa-sigstore/)).
2. **Dirty-Tree & Unpinned-Flag Nondeterminism:** Embedding `dirty` markers in prerelease metadata catches local ad-hoc builds, but if compiler flags or Nix inputs are passed as unrecorded CLI overrides rather than committed files, provenance cannot guarantee rebuild equivalence.
3. **SemVer Build Metadata Ignored in Precedence:** Per SemVer 2.0.0, `+build` metadata does not affect version precedence; systems must never rely on `+g<sha>` alone to order two builds sharing the same `X.Y.Z` without comparing commit ancestry or prerelease identifiers.
4. **In-Pipeline Self-Verification Fallacy:** Verifying signatures or provenance inside the same CI job that produced them provides zero isolation; verification must run at deploy/admission time (e.g., Launchpad deploy gate or Cloudflare Worker release controller).

## 5. Cross-Platform, Nix & Polyglot Implications

- **Rust (`Cargo.toml`) & Zig (`build.zig.zon`):** Neither Cargo nor Zig resolves SemVer ranges dynamically from raw Git tags; both rely on lockfile/hash pinning (`Cargo.lock`, `.zon` content hash). Unit tags (`<unit>/vX.Y.Z`) therefore serve as human- and CI-legible release anchors that map 1-to-1 to immutable commit SHAs.
- **Nix Flakes & Cloudflare Binary Cache:** Combining Git-tag release authority with `flake.lock` input hashes aligns naturally with SLSA v1.0's `resolvedDependencies` principle: every build input is pinned in source control rather than injected via untrusted `externalParameters`.

## 6. Related Entities for Recursive Discovery

- SLSA v1.0 Build Levels 0–3 & GitHub Actions Artifact Attestations
- Sigstore `gitsign` / `cosign` keyless OIDC signing & Rekor transparency log
- PubGrub / SAT dependency version solvers (Cargo, uv, Dart pub)

## 7. Concrete Relevance to `developing-today/code`

- **Normative Spec & Implementation:** `doc/2026-12-15T12-07-22Z_design_version-algebra/` (PR `#25950`) and `#25900` (`archer/25900-version-core` @ `125e7d9a`).
- **Actionable Hardening:**
  1. Pair `<unit>/vX.Y.Z` tag creation with GitHub repository rulesets blocking tag force-push/deletion for release namespaces.
  2. Emit SLSA v1.0 in-toto provenance attestations (Build L2 via hosted GitHub Actions) for `id`, `cf-worker`, and Nix release artifacts, verifying the attestation subject digest and workflow identity at deploy admission rather than only inside CI.
  3. Keep all build flags inside committed `flake.nix` / `Cargo.toml` / `build.zig` files so `externalParameters` stays minimal.

## 8. Primary Citations & Links

- [SLSA v1.0 Provenance Specification](https://slsa.dev/spec/v1.0/provenance)
- [Verified Builds: SLSA Provenance and Sigstore Signing](https://guptadeepak.com/guides/verified-builds-slsa-sigstore/)
- [Cargo Git Tag Resolution Semantics](https://stackoverflow.com/questions/58439739/does-cargo-use-semver-with-git-tags)
