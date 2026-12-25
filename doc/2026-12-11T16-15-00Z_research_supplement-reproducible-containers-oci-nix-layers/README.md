# Research Supplement: Reproducible OCI Images, Nix Layered Packaging, and Lazy Image Pulling (Track G: G28-G30)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track G (G28 OCI Image Spec content-addressed manifests and reproducibility, G29 Nix deterministic layered container builds, G30 eStargz and Nydus lazy chunked pulling)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Deploying ID relays, headless workers, and self-hosted nodes reliably across developer machines and clusters requires reproducible, fast-starting container artifacts:

1. How does the OCI Image Specification structure content-addressed manifests, config digests, and filesystem layers, and what causes non-determinism in conventional Dockerfile builds?
2. How does Nix `dockerTools.buildLayeredImage` produce byte-reproducible, maximally cached OCI layers without a running Docker daemon?
3. How do lazy image formats (eStargz and Nydus) eliminate cold-start wait times by fetching only the file chunks read during startup?

## 2. Primary Source Findings

### 2.1 OCI Image Spec and Reproducible Builds (G28)

The OCI Image Specification models a container image as a Merkle graph: an Image Index points to per-architecture Image Manifests, each referencing a JSON Config blob and an ordered list of compressed filesystem layer tarballs keyed by SHA-256 digest (see [OCI Image Specification](https://github.com/opencontainers/image-spec)).

Conventional `Dockerfile` builds frequently break bit-for-bit reproducibility due to unpinned OS package repositories, varying file mtimes (`SOURCE_DATE_EPOCH`), nondeterministic tar entry ordering, and embedded build timestamps (see [Reproducible Builds Documentation](https://reproducible-builds.org/docs/)).

### 2.2 Nix Deterministic Layered Container Builds (G29)

Nixpkgs `dockerTools.buildLayeredImage` builds OCI/Docker tarballs directly from the Nix store dependency graph (see [Nixpkgs Manual](https://nixos.org/manual/nixpkgs/stable/)):

- **Popularity-ordered layering**: Nix places the most widely shared, slowest-changing store paths (such as `glibc` and TLS certificates) in lower layers and the fast-changing application binary in the top layer, maximizing registry layer reuse across releases.
- **Zero-timestamp normalization**: All file timestamps are clamped to the Unix epoch (1970-01-01) and tar headers are sorted deterministically, so rebuilding the same flake input produces the exact same OCI digest.

### 2.3 Lazy Container Pulling: eStargz and Nydus (G30)

Traditional OCI pulls must download and decompress every layer tarball before starting the container, even if startup touches less than 10% of the files:

- **eStargz (`stargz-snapshotter`)** (see [containerd/stargz-snapshotter](https://github.com/containerd/stargz-snapshotter)): Formats gzip layers as seekable independent chunks with a footer Table of Contents (TOC) while remaining 100% backward-compatible with standard OCI registries and runtimes.
- **Nydus (RAFS)** (see [Nydus Image Service](https://nydus.dev/)): Separates a compact content-addressed metadata bootstrap from chunked, deduplicated data blobs, enabling on-demand HTTP range reads and peer-to-peer chunk sharing.

## 3. Comparative Summary

| Technique               | Registry Compatibility             | Determinism                    | Cold-Start Pull Cost           | Best Fit in ID                               |
| ----------------------- | ---------------------------------- | ------------------------------ | ------------------------------ | -------------------------------------------- |
| Standard Dockerfile OCI | Universal                          | Low without strict pinning     | Full layer download            | Legacy third-party bases                     |
| Nix `buildLayeredImage` | Universal OCI                      | Bit-for-bit reproducible       | Minimal delta (top layer only) | ID relay and server container releases       |
| eStargz                 | Universal OCI (gzip compat)        | Reproducible with sorted TOC   | On-demand chunk range reads    | Large toolchains or multi-binary workers     |
| Nydus (RAFS)            | OCI artifacts / custom snapshotter | Content-addressed chunk Merkle | On-demand + cross-image dedup  | High-density fleet or serverless cold starts |

## 4. Design Takeaways for ID

1. **Build self-hosted ID relay images via Nix `buildLayeredImage`**: Reusing the existing Nix flake dependency graph guarantees byte-identical OCI digests and tiny top-layer diffs on every commit.
2. **Normalize timestamps and archive ordering in any packaged artifact**: Clamping `mtime` and sorting directory entries ensures content-addressed caches achieve high hit rates across CI builders.
3. **Keep runtime containers minimal before adding lazy-pull complexity**: Small static Rust binaries in distroless/Nix layers already start in milliseconds; reserve eStargz/Nydus for heavy multi-gigabyte worker images.

## 5. References

1. [OCI Image Specification](https://github.com/opencontainers/image-spec)
2. [Reproducible Builds Documentation](https://reproducible-builds.org/docs/)
3. [Nixpkgs Manual](https://nixos.org/manual/nixpkgs/stable/)
4. [containerd/stargz-snapshotter](https://github.com/containerd/stargz-snapshotter)
5. [Nydus Image Service](https://nydus.dev/)
   | Technique | Registry Compatibility | Determinism | Cold-Start Pull Cost | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | Standard Dockerfile OCI | Universal | Low without strict pinning | Full layer download | Legacy third-party bases |
   | Nix `buildLayeredImage` | Universal OCI | Bit-for-bit reproducible | Minimal delta (top layer only) | ID relay and server container releases |
   | eStargz | Universal OCI (gzip compat) | Reproducible with sorted TOC | On-demand chunk range reads | Large toolchains or multi-binary workers |
   | Nydus (RAFS) | OCI artifacts / custom snapshotter | Content-addressed chunk Merkle | On-demand + cross-image dedup | High-density fleet or serverless cold starts |
