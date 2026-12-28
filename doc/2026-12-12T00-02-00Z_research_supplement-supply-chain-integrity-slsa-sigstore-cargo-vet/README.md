# Software Supply-Chain Integrity: SLSA Provenance, Sigstore, and Cargo Vet/Audit

- **Workstream**: `#21513` (Refs `#18437`, `#20785`)
- **Track / Cells**: Track E (`E46`, `E47`, `E48`)
- **Status**: Additive research supplement (touches no frozen `2026-12-02` track records)
- **Producer seat / batch**: `code-producer-seat` / `21513-b38`
- **Date (UTC)**: `2026-12-12T00:02:00Z`

## 1. Purpose and Scope

A local-first personal datastore handles sensitive user knowledge and credentials; a compromised transitive Rust crate or tampered release artifact would undermine every downstream cryptographic guarantee. This supplement synthesizes build provenance (SLSA v1.0, `in-toto`), keyless transparency-backed signing (Sigstore), and Rust dependency vetting (`cargo-vet`, RustSec) into a practical supply-chain defense posture for `pkgs/id`.

## 2. Primary Precedents and Mechanisms

### E46: Build Provenance and Attestations (SLSA v1.0 & `in-toto`)

- **SLSA v1.0 Build Levels**: Defines progressive assurance levels from basic scripted provenance (Build L1) to hosted build-service signed provenance (Build L2) and hardened, isolated, non-falsifiable build platforms (Build L3) ([SLSA v1.0 Spec](https://slsa.dev/spec/v1.0/)).
- **`in-toto` Attestation Framework**: Provides a standard JSON envelope (`Statement` binding artifact SHA256 subjects to typed `predicate` payloads such as SLSA Provenance or VEX) so downstream consumers can verify build origin mechanically before executing a binary ([in-toto](https://in-toto.io/)).

### E47: Keyless Artifact Signing and Transparency (Sigstore)

- **Sigstore Stack**: Replaces brittle long-lived GPG/signing keys with short-lived X.509 certificates issued by Fulcio (bound to CI OIDC workload identities), signed via Cosign, and recorded in the immutable Rekor transparency log so any unauthorized release signature is publicly auditable ([Sigstore Documentation](https://docs.sigstore.dev/)).
- **Consumer Verification**: Users and package managers verify both the artifact digest and the exact CI repository/workflow OIDC identity embedded in the Fulcio certificate rather than trusting a manually copied public key.

### E48: Rust Dependency Auditing (`cargo-vet` & RustSec)

- **RustSec Advisory Database**: Tracks known vulnerabilities (`RUSTSEC-*`), unmaintained crates, and unsound APIs across crates.io, enforced in CI via `cargo-audit` or `cargo-deny` ([RustSec](https://github.com/rustsec/rustsec)).
- **Mozilla `cargo-vet`**: Goes beyond known-CVE blacklists by requiring every third-party crate version in `Cargo.lock` to have an explicit audit entry (local or imported from trusted organizations like Mozilla, Google, or Bytecode Alliance) and tracking incremental diff audits on version bumps ([cargo-vet](https://mozilla.github.io/cargo-vet/)).

## 3. Comparative Design Matrix

| Control Layer                  | Threat Mitigated                               | Primary Tool / Standard                | Enforcement Point             |
| :----------------------------- | :--------------------------------------------- | :------------------------------------- | :---------------------------- |
| Known CVE / unsoundness check  | Publicly disclosed vulns in crates             | RustSec (`cargo-audit` / `cargo-deny`) | PR CI + nightly cron          |
| Source-level dependency review | Malicious crate publish / account takeover     | `cargo-vet` (diff audits + imports)    | `Cargo.lock` change gate      |
| Build provenance attestation   | Compromised developer laptop / tampered binary | SLSA v1.0 + `in-toto`                  | Release CI workflow           |
| Public signature transparency  | Rogue release signing / key theft              | Sigstore (Fulcio + Rekor + Cosign)     | Release publish + user verify |

## 4. Concrete Implications for `pkgs/id`

1. **Gate `Cargo.lock` updates on RustSec + `cargo-vet`**: Pair automated advisory checks with incremental diff review for high-risk crates (crypto, networking, proc-macros, `build.rs` scripts).
2. **Emit SLSA / `in-toto` provenance on releases**: Generate signed provenance attestations tied to the exact git commit SHA and CI workflow identity for every published `id` binary.
3. **Document offline verification steps**: Publish concise `cosign verify-blob` / SHA256 verification commands alongside release artifacts so security-conscious users can verify downloads independently.

## 5. Primary Sources (Verified HTTP 200)

1. OpenSSF, _SLSA v1.0 Specification_: https://slsa.dev/spec/v1.0/
2. Sigstore Documentation, _Fulcio, Rekor, and Cosign_: https://docs.sigstore.dev/
3. Mozilla, _`cargo-vet` Supply-Chain Auditing for Rust_: https://mozilla.github.io/cargo-vet/
4. RustSec, _RustSec Advisory Database_ (GitHub): https://github.com/rustsec/rustsec
5. Linux Foundation, _`in-toto` Attestation Framework_: https://in-toto.io/
   | Control Layer | Threat Mitigated | Primary Tool / Standard | Enforcement Point |
   | :--- | :--- | :--- | :--- |
   | Known CVE / unsoundness check | Publicly disclosed vulns in crates | RustSec (`cargo-audit` / `cargo-deny`) | PR CI + nightly cron |
   | Source-level dependency review | Malicious crate publish / account takeover | `cargo-vet` (diff audits + imports) | `Cargo.lock` change gate |
   | Build provenance attestation | Compromised developer laptop / tampered binary | SLSA v1.0 + `in-toto` | Release CI workflow |
   | Public signature transparency | Rogue release signing / key theft | Sigstore (Fulcio + Rekor + Cosign) | Release publish + user verify |
6. OpenSSF, _SLSA v1.0 Specification_: https://slsa.dev/spec/v1.0/
7. Sigstore Documentation, _Fulcio, Rekor, and Cosign_: https://docs.sigstore.dev/
8. Mozilla, _`cargo-vet` Supply-Chain Auditing for Rust_: https://mozilla.github.io/cargo-vet/
9. RustSec, _RustSec Advisory Database_ (GitHub): https://github.com/rustsec/rustsec
10. Linux Foundation, _`in-toto` Attestation Framework_: https://in-toto.io/
