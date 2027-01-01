# ORAS v1.4, `regctl` v0.11.7 & Sigstore Cosign v3 (2026): Multi-Arch OCI Image Indexes, OCI 1.1 Referrers API, and Reproducible Attestations for `nix2container`, Talos & Fleet

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `research-library-lane4-b215-v1`
- **Status**: `r2` deep-dive research article (strictly additive; `Refs #20785`)
- **Date**: 2026-12-31
- **Repository Baseline**: `developing-today/code` (`origin/main` @ `01b5ed7d52d9fccee0035ebeeb11982c6be7a486`)

## Executive Summary

Building reproducible, archive-less container images with `nix2container` solves single-architecture Nix-to-OCI assembly, but shipping production workloads across `linux/amd64` and `linux/arm64` nodes on Talos Linux and Kubernetes requires three additional daemonless registry primitives: **byte-preserving multi-arch OCI Image Index assembly**, **reproducible OCI 1.1 artifact/SBOM attachment**, and **cryptographic signing/attestation over the Referrers API**.

By late December 2026, three Go-based, daemonless tools define the clean production stack for `developing-today/code` (`id`, `fleet`, `launchpad`):

1. **ORAS CLI `v1.4.0+` (Nov–Dec 2026)**: Rebuilt on **ORAS Go `v3.0.0`** with unified registry configuration, mirrors, trust policy, concurrency-safe `ORAS_CACHE` (removing shared `index.json` contention), `SOURCE_DATE_EPOCH` deterministic timestamps for `oras push`/`oras attach`, `oras pull --max-unpack-size`, and multi-arch overwrite warnings (`oras copy --platform`).
2. **`regclient` / `regctl` `v0.11.7` (Oct 21, 2026)**: Daemonless OCI registry client (plus `regsync` and `regbot`) that preserves multi-arch OCI Image Index digests **byte-for-byte** (avoiding `skopeo copy --all` layer recompression drift) and traverses/copies full OCI 1.1 Referrers graphs.
3. **Sigstore Cosign `v3.0.5+` (2026)**: Flips four v2.6 opt-ins to defaults (`--new-bundle-format`, `--trusted-root`, `--use-signing-config`, statement-based attestations), enforces signed timestamps (TSA) with Rekor v2, adds `--registry-referrers-mode oci-1-1`, and patches `GHSA-whqx-f9j3-ch6m` and `CVE-2026-24122` as downstream admission controllers (e.g., Kubewarden `1.40`) deprecate legacy Cosign v1 detached signatures.

---

## 1. Daemonless OCI Tooling Matrix (Late 2026)

| Tool & Version                                                                                                                                                                                               | Primary Role                                                                                                           | Multi-Arch Index Fidelity                                                                                                               | OCI 1.1 Referrers Support                                                                             | Key 2026 Capabilities & Caveats                                                                                                                                                                              |
| :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **ORAS CLI `v1.4.0+`** ([ORAS Blog, Nov 19, 2026](https://oras.land/blog/oras-v1.4.0); [GitHub Releases](https://github.com/oras-project/oras/releases))                                                     | Arbitrary OCI artifacts, SBOMs, backups, Referrers attach/discover                                                     | Preserves indexes; `oras copy --platform` warns before clobbering multi-arch tags (`#2404`)                                             | First-class (`oras attach`, `oras discover`)                                                          | Powered by ORAS Go `v3.0.0`; `SOURCE_DATE_EPOCH` reproducible timestamps (Dec 16, 2026); `oras pull --max-unpack-size`; lock-free shared `ORAS_CACHE` (`#2329`); separate source/dest creds on same registry |
| **`regctl` (`regclient`) `v0.11.7`** ([deps.dev, Oct 21, 2026](https://deps.dev/go/github.com%2Fregclient%2Fregclient/v0.11.7); [containertools.dev, Dec 26, 2026](https://containertools.dev/image-tools/)) | Multi-arch OCI Index assembly, registry mirroring (`regsync`), Lua automation (`regbot`), image mutation (`image mod`) | **Byte-for-byte identical** index digests ([Podostack, Sep 22, 2026](https://podostack.com/p/issue-036-podgroup-crane-rbac-escalation)) | Full Referrers copy/traversal (tested carrying 33 referrer manifests across 8 platforms + index)      | Handles rate-limited registries natively; **governance caveat**: nearly single-maintainer bus factor (Brandon Mitchell, OCI spec maintainer)                                                                 |
| **`crane` (`go-containerregistry`) `v0.22.1`** ([containertools.dev](https://containertools.dev/image-tools/))                                                                                               | Fast static binary for copy, inspect, mutate, append, local registry serve                                             | **Byte-for-byte identical** index digests                                                                                               | Partial / lower-level compared to ORAS & `regctl`                                                     | Strong Google backing; minimal CLI surface; ideal for simple copy/mutate jobs                                                                                                                                |
| **`skopeo` `v1.25.2`** ([containertools.dev](https://containertools.dev/image-tools/); [AugmentedMind.de](https://www.augmentedmind.de/2025/03/30/the-9-best-docker-registry-tools/))                        | Registry-to-local-storage / Nix `nix2container` transport (`copyToRegistry`)                                           | Plain `copy` drops to 1 platform; `copy --all` can **change index digest** when recompressing uncompressed layers                       | Lacks native OCI Referrers / arbitrary artifact workflow                                              | CNCF Sandbox project with wide adoption; keep for `nix2container` single-arch push transport, not multi-arch index assembly or referrers                                                                     |
| **Sigstore Cosign `v3.0.5+`** ([CHANGELOG.md](https://github.com/sigstore/cosign/blob/main/CHANGELOG.md); [Safeguard.sh](https://safeguard.sh/resources/blog/cosign-v3-migration-guide-2026))                | Keyless/keyed OCI signing, SLSA provenance & in-toto attestations                                                      | Signs index digests and/or per-platform digests                                                                                         | Default protobuf bundle format; `--registry-referrers-mode oci-1-1`; `cosign tree` OCI 1.1+ (`#4205`) | Flips 4 defaults (`--new-bundle-format`, `--trusted-root`, `--use-signing-config`, statement attestations); enforces TSA for Rekor v2; fixes `GHSA-whqx-f9j3-ch6m` & `CVE-2026-24122`                        |

---

## 2. Deep Dive: ORAS v1.4 & Dec 2026 Reproducibility Features

ORAS CLI `v1.4.0` (released November 17, 2026; [ORAS v1.4.0 announcement](https://oras.land/blog/oras-v1.4.0)) migrated the CLI onto **ORAS Go `v3.0.0`**, introducing unified registry configuration, mirrors, trust policy, and content verification, followed by a December 16, 2026 release ([GitHub Releases](https://github.com/oras-project/oras/releases)) targeting CI determinism and safety:

- **Deterministic Artifact Timestamps (`SOURCE_DATE_EPOCH`)**: `oras push` and `oras attach` honor `SOURCE_DATE_EPOCH` (`#2039`, `#2546`), eliminating non-deterministic manifest timestamps when attaching CycloneDX/SPDX SBOMs, OpenTofu modules, or Kubernetes OCI `ImageVolume` assets (see [Kubernetes 1.36 Security GA Primitives & OCI VolumeSource (KEP-4639)](./kubernetes-136-security-ga-primitives-pod-user-namespaces-kep127-oci-volumesource-kep4639-kubelet-authz-kep2862-and-cve-2026-126533-1368-floor-on-talos-113-to-114-for-fleet-and-launchpad-2026.md) and [OpenTofu 1.10–1.13.11 OCI Registries](./opentofu-110-to-11311-2025-2026-client-side-state-encryption-openbao-gcp-kms-aad-oci-registries-ephemeral-values-and-vs-terraform-117-for-fleet-talos-and-cloudflare-2026.md)).
- **Shared CI Cache Without Lock Contention (`ORAS_CACHE`)**: Removing `index.json` from the `ORAS_CACHE` store (`#2329`) allows parallel CI matrix jobs on a shared build host to read/write the same cache directory without corrupting index metadata.
- **Unpack Zip-Bomb / Layer-Bloat Guard**: `oras pull --max-unpack-size` (`#2562`) caps unpacked layer expansion when pulling untrusted or third-party OCI artifacts in CI or edge runners (default `0` = unlimited; always set an explicit bound in automation).
- **CI Diagnostics & Guardrails**: Non-TTY `oras push`/`oras attach` emits upload progress every 30 seconds (`#2508`, `#2533`) so large pushes do not trigger CI idle-output timeouts; `oras copy --platform` warns before overwriting a multi-arch tag with a single-platform manifest (`#2404`); and per-command auth caching (`#2306`) plus separate `--from-*`/`--to-*` credentials prevent cross-tenant token leakage on the same registry.

---

## 3. Deep Dive: `regctl` v0.11.7 & Why Multi-Arch Index Fidelity Matters

In `nix2container` workflows (see [nix2container 1.1.0 vs. dockerTools & nix-snapshotter](./nix2container-110-vs-dockertools-nix-snapshotter-and-buildkit-0352-reproducible-archive-less-nix-to-oci-builds-for-talos-fleet-launchpad-and-r2-2026.md) and the [`nix-oci` flake-parts integration](https://flake.parts/options/nix-oci.html)), each architecture (`x86_64-linux`, `aarch64-linux`) is built independently as a deterministic single-arch image and pushed by digest.

### Failure Mode: Digest Drift Under `skopeo`

Empirical testing in September 2026 ([Podostack Issue 036](https://podostack.com/p/issue-036-podgroup-crane-rbac-escalation)) showed that mirroring `registry.k8s.io/pause:3.10` with plain `skopeo copy` stripped the multi-arch index down to a single platform, and even `skopeo copy --all` produced a **different index digest** because `skopeo` gzip-recompressed two uncompressed layers in transit. By contrast, both `crane v0.22.1` and `regctl v0.11.6` preserved the upstream OCI Image Index **byte-for-byte** (`cmp` returned zero differences).

### Where `regctl` Wins for `developing-today/code`

- **Multi-Arch Index Assembly**: `regctl index create` combines the immutable `amd64` and `arm64` digests pushed by `nix2container` into a single OCI Image Index without touching or recompressing layer blobs.
- **Referrer-Preserving Mirroring (`regsync`)**: When mirroring signed upstream images (Talos extensions, Kubernetes components, distroless bases) into private/homelab registries, `regctl`/`regsync` carries the full Referrers graph (Cosign bundles on the index plus per-platform SBOMs and attestations) without breaking signature digests.
- **Mitigating Bus-Factor Risk**: Because `regclient` is largely maintained by a single author, pin `regctl` versions in Nix flakes, keep scripts adhering strictly to standard OCI 1.1 Index/Referrers semantics, and verify `crane`/`oras` as clean fallback tools for copy and attach steps.

---

## 4. Deep Dive: Sigstore Cosign v3 (`v3.0.5+`) & OCI 1.1 Referrers

Cosign `v3.0` ([`sigstore/cosign` CHANGELOG](https://github.com/sigstore/cosign/blob/main/CHANGELOG.md); [Cosign v3.0 Migration Guide 2026](https://safeguard.sh/resources/blog/cosign-v3-migration-guide-2026)) promotes four v2.6 opt-in behaviors to defaults:

1. **Protobuf Bundle Format (`--new-bundle-format`)**: Signatures and attestations are stored as self-contained Sigstore protobuf bundles (OCI artifacts/referrers) rather than legacy `.sig`/`.att` tag suffixes.
2. **Portable Trust Root (`--trusted-root`)**: Loads `$XDG_CONFIG_HOME/sigstore/trusted_root.json` (or embedded public-good root), supporting multiple Rekor instances (e.g., Rekor v1 + Rekor v2) with validity windows during log rotations without re-signing legacy artifacts.
3. **Signing Config (`--use-signing-config`)**: Pulls Fulcio, Rekor, and TSA URLs from `signing_config.json` (TUF PGI or private PKI via `cosign signing-config create`).
4. **Statement-Based In-Toto Attestations**: Standardized provenance and SBOM attestation envelopes.

### Critical 2026 Security & Compatibility Requirements

- **Minimum Patched Version**: Enforce **`cosign >= v3.0.5`** to pick up `GHSA-whqx-f9j3-ch6m` (bundle verify path fix for legacy bundle/trusted root, `#4623`) and `CVE-2026-24122` ([OpenCVE](https://app.opencve.io/cve/CVE-2026-24122)).
- **Rekor v2 Timestamping**: Cosign v3 automatically enforces signed timestamps (TSA) for Rekor v2 and Fulcio signing (`#4666`, `#4683`), with mTLS support for private TSA endpoints (`#4620`).
- **OCI 1.1 Referrers Mode**: Passing `--registry-referrers-mode oci-1-1` stores bundles via the OCI 1.1 Referrers API rather than fallback tags—note this flag is v3-only (non-rollbackable to v2.6) and requires registry Referrers API support (GHCR, GAR, Zot, Harbor 2.11+).
- **Admission Controller Cutover**: Downstream Kubernetes admission controllers such as **Kubewarden Admission Controller `1.40`** ([Dec 21, 2026 release](https://www.kubewarden.io/blog/2026/12/admission-controller-1.40-release/)) have formally deprecated legacy Cosign v1 detached signatures ahead of planned Cosign v4 removal. New `developing-today/code` pipelines should emit v3 bundles from day one rather than legacy `.sig` tags.

---

## 5. End-to-End Reference Pipeline for `developing-today/code`

For `id`, `fleet`, and `launchpad` container releases targeting Talos Linux `1.14`–`1.15` (see [OCI Runtimes `runc` 1.6.1, `crun` 1.32 & `youki` 0.8.0 on Talos 1.15](./oci-runtimes-runc-161-crun-132-and-youki-080-dec-2026-tmpcopyup-criu-symlink-cves-libpathrs-and-talos-115-kubernetes-hardening-2026.md)):

1. **Per-Arch Build & Digest Push (`nix2container`)**: Build `x86_64-linux` and `aarch64-linux` images archive-lessly via `nix2container` and push each single-arch manifest by digest (no floating arch tags).
2. **Multi-Arch Index Assembly (`regctl v0.11.7+`)**: Assemble the multi-arch OCI Image Index with `regctl index create <repo>:<tag> --ref <repo>@sha256:<amd64> --ref <repo>@sha256:<arm64>`, preserving layer and manifest digests byte-for-byte.
3. **Reproducible SBOM / OCI Artifact Attachment (`oras v1.4.0+`)**: Attach CycloneDX/SPDX SBOMs or OCI `ImageVolume` data bundles to the index digest with `SOURCE_DATE_EPOCH` set and shared `ORAS_CACHE` enabled.
4. **Bundle Signing & Provenance (`cosign v3.0.5+`)**: Sign the multi-arch index digest (and optionally per-arch manifests) using Cosign v3 default protobuf bundles (`--registry-referrers-mode oci-1-1` where supported) and verify via `--trusted-root` + `--certificate-identity-regexp` in Kubernetes admission controllers and `regsync` promotion gates.

---

## References

- [Announcing ORAS CLI v1.4.0 — powered by ORAS Go v3 (Nov 19, 2026)](https://oras.land/blog/oras-v1.4.0)
- [ORAS CLI GitHub Releases (`oras-project/oras`)](https://github.com/oras-project/oras/releases)
- [`regclient/regclient` v0.11.7 Package Metadata (Open Source Insights, Oct 21, 2026)](https://deps.dev/go/github.com%2Fregclient%2Fregclient/v0.11.7)
- [Image Tools: `crane`, `skopeo`, `regctl`, `oras`, `umoci` (containertools.dev, Dec 26, 2026)](https://containertools.dev/image-tools/)
- [Podostack Issue 036: `skopeo`, `crane`, `regctl` Index & Referrers Fidelity (Sep 22, 2026)](https://podostack.com/p/issue-036-podgroup-crane-rbac-escalation)
- [The 9 Best Docker Registry Tools (`regctl`, `regsync`, `regbot`, `skopeo`, `crane`) (AugmentedMind.de, Mar 30, 2025)](https://www.augmentedmind.de/2025/03/30/the-9-best-docker-registry-tools/)
- [Sigstore Cosign `CHANGELOG.md` (`sigstore/cosign`)](https://github.com/sigstore/cosign/blob/main/CHANGELOG.md)
- [Cosign v3.0 Migration Guide 2026 (Safeguard.sh, Feb 25, 2026)](https://safeguard.sh/resources/blog/cosign-v3-migration-guide-2026)
- [Kubewarden Admission Controller 1.40 Release — Deprecating Legacy Cosign v1 Signatures (Dec 21, 2026)](https://www.kubewarden.io/blog/2026/12/admission-controller-1.40-release/)
- [OpenCVE: `CVE-2026-24122` (`sigstore/cosign` v3.0.5)](https://app.opencve.io/cve/CVE-2026-24122)
- [`nix-oci` (`flake-parts`) Options — `nix2container`, `regctl`, `skopeo`](https://flake.parts/options/nix-oci.html)
