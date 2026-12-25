# Research Supplement: Software Update Security, Transparency Logs, and Build Provenance (Track G: G25-G27)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track G (G25 The Update Framework role separation and rollback/freeze defenses, G26 Sigstore Fulcio and Rekor transparency logs, G27 SLSA and in-toto build provenance attestations)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement examines supply-chain verification primitives for ID package distribution, channel updates, and signed artifact reconciliation:

1. How does TUF prevent freeze, rollback, and mix-and-match attacks even when online repository signing keys are compromised?
2. How does Sigstore replace long-lived developer GPG keys with short-lived OIDC-bound certificates and append-only transparency logs?
3. How do SLSA and in-toto attestations link a distributed binary or package back to its exact source commit and hermetic build invocation?

## 2. Primary Source Findings

### 2.1 The Update Framework (TUF) Role Separation (G25)

TUF defines four top-level metadata roles with distinct compromise-recovery budgets and expiration windows (see [The Update Framework](https://theupdateframework.io/) and [TUF Specification](https://theupdateframework.github.io/specification/latest/)):

- **Root**: Offline threshold-signed trust anchor that delegates keys to the other roles and rotates compromised keys.
- **Timestamp**: Online, short-lived metadata (often hours) that indicates whether any new repository state exists, defeating freeze attacks.
- **Snapshot**: Records consistent version numbers across all targets metadata files so clients reject mix-and-match combinations from different repository states.
- **Targets**: Lists artifact digests, lengths, and optional delegated sub-roles per maintainer or channel.

Operational property for ID channels: clients persist the last verified `timestamp` and `snapshot` version numbers locally so any repository downgrade attempt is rejected as a rollback unless an explicit channel-switch decision is recorded.

### 2.2 Sigstore Keyless Signing and Transparency Logs (G26)

Sigstore reduces key-management friction by combining ephemeral keypairs, OIDC identity binding, and a public Merkle transparency log (see [Sigstore Documentation](https://docs.sigstore.dev/)):

- **Fulcio** issues short-lived X.509 code-signing certificates tied to an OIDC identity (such as a GitHub Actions workflow or maintainer account).
- **Rekor** records an immutable, timestamped inclusion proof of the signature and certificate in an append-only Merkle tree, allowing offline verification even after the short-lived certificate expires.

### 2.3 SLSA and in-toto Build Provenance (G27)

While signing confirms _who_ published an artifact, provenance confirms _how_ it was built (see [SLSA v1.0 Specification](https://slsa.dev/spec/v1.0/) and [in-toto Framework](https://in-toto.io/)).

- **SLSA Provenance**: A signed in-toto statement binding output artifact digests to the exact source repository URI, commit digest, build platform, and entry-point parameters.
- **Hermetic build levels**: Higher SLSA levels require the build service (rather than the build script itself) to generate and sign the provenance attestation inside an isolated environment.

## 3. Comparative Summary

| Framework      | Primary Threat Mitigated                  | Trust Anchor                    | Offline Verification         | Key Role in ID                                |
| -------------- | ----------------------------------------- | ------------------------------- | ---------------------------- | --------------------------------------------- |
| TUF            | Rollback, freeze, mix-and-match           | Offline threshold Root metadata | Yes (with cached metadata)   | Package channel updates and rollback checks   |
| Sigstore       | Stolen long-lived signing keys            | Fulcio CA + Rekor Merkle log    | Yes (with signed bundle/SCT) | Ephemeral release and plugin signing          |
| SLSA / in-toto | Compromised build steps / tampered source | Isolated builder identity       | Yes (signed attestation)     | Verifying package builds match source commits |

## 4. Design Takeaways for ID

1. **Adopt TUF-style monotonic version checks for update channels**: Tracking local `snapshot` and `targets` versions ensures channel rollbacks require an explicit user or policy decision rather than happening silently.
2. **Bundle offline verification proofs alongside artifacts**: Shipping Sigstore-style verification bundles or TUF metadata snapshots with packages lets air-gapped or offline ID nodes verify provenance without calling remote logs.
3. **Separate publisher identity from build provenance**: Record both who authored a package and which hermetic builder produced its compiled artifact.

## 5. References

1. [The Update Framework](https://theupdateframework.io/)
2. [TUF Specification](https://theupdateframework.github.io/specification/latest/)
3. [Sigstore Documentation](https://docs.sigstore.dev/)
4. [SLSA v1.0 Specification](https://slsa.dev/spec/v1.0/)
5. [in-toto Framework](https://in-toto.io/)
   While signing confirms _who_ published an artifact, provenance confirms _how_ it was built (see [SLSA v1.0 Specification](https://slsa.dev/spec/v1.0/) and [in-toto Framework](https://in-toto.io/)).
   | Framework | Primary Threat Mitigated | Trust Anchor | Offline Verification | Key Role in ID |
   | --- | --- | --- | --- | --- |
   | TUF | Rollback, freeze, mix-and-match | Offline threshold Root metadata | Yes (with cached metadata) | Package channel updates and rollback checks |
   | Sigstore | Stolen long-lived signing keys | Fulcio CA + Rekor Merkle log | Yes (with signed bundle/SCT) | Ephemeral release and plugin signing |
   | SLSA / in-toto | Compromised build steps / tampered source | Isolated builder identity | Yes (signed attestation) | Verifying package builds match source commits |
