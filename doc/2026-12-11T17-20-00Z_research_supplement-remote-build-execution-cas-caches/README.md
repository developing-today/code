# Research Supplement: Remote Build Execution, Content-Addressed Build Caches, and Nix Substituters (Track G: G31-G33)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track G (G31 Bazel REAPI Action Cache and CAS separation, G32 Nix binary cache substituters and narinfo signature verification, G33 cache-key poisoning prevention and multi-tenant CI isolation)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Large Rust, TypeScript, and multi-target workspaces in ID and its developer tooling need fast, reproducible builds across local developer machines and CI fleets without compromising supply-chain integrity:

1. How does the Bazel Remote Execution API (REAPI) separate the Content Addressable Storage (CAS) from the Action Cache (AC), and why is that split critical for both caching and remote execution?
2. How do Nix binary cache substituters verify `.narinfo` signatures and content hashes before trusting prebuilt store paths?
3. What threat model governs shared build caches (cache poisoning, unmodeled host inputs), and how should read/write trust boundaries be structured?

## 2. Primary Source Findings

### 2.1 Bazel REAPI: CAS vs. Action Cache (G31)

The Bazel Remote Execution API defines two distinct stores: an immutable Content Addressable Storage (CAS) keyed by cryptographic digest (`hash/size_bytes`) of input/output blobs and directory trees, and a mutable Action Cache (AC) mapping an `Action` digest (command, input root digest, platform properties) to an `ActionResult` pointing into the CAS (see [bazelbuild/remote-apis Specification](https://github.com/bazelbuild/remote-apis), [Bazel Remote Caching](https://bazel.build/remote/caching), and [Bazel Remote Execution](https://bazel.build/remote/rbe)).

- **Self-verifying CAS, trust-sensitive AC**: Any client can verify a CAS blob against its requested digest, but an Action Cache entry asserts that executing `Action X` produced `Output Y`. Consequently, AC write access is equivalent to code-execution trust in downstream builds.
- **Lightweight cache servers**: Dedicated HTTP/gRPC cache daemons such as `bazel-remote` provide bounded LRU disk caches with optional S3/GCS backing and read-only vs. read-write endpoint separation (see [buchgr/bazel-remote Repository](https://github.com/buchgr/bazel-remote)).

### 2.2 Nix Binary Cache Substituters (G32)

Nix binary caches serve serialized store paths (`.nar` archives, typically zstd/xz compressed) alongside small `.narinfo` metadata files carrying `StorePath`, `NarHash`, `References`, and Ed25519 `Sig` lines (see [Nix Binary Cache Substituter Manual](https://nixos.org/manual/nix/stable/package-management/binary-cache-substituter)).

- **Input-addressed trust vs. content-addressed verification**: Traditional input-addressed Nix store paths require a valid signature from a configured `trusted-public-keys` entry before substitution; content-addressed outputs (`ca-derivations`) additionally bind the output hash directly, narrowing the trust surface.
- **Closure-level reuse**: Because `.narinfo` declares exact runtime `References`, clients can fetch complete dependency closures in parallel over plain HTTPS CDNs (such as Cloudflare R2) with zero custom server compute.

### 2.3 Cache Poisoning and Multi-Tenant Isolation (G33)

Shared build caches fail silently when builds depend on unmodeled host state (timestamps, host CPU flags, ambient environment variables, network fetches) or when untrusted pull requests can write to the main branch cache namespace.

- **Strict write gating**: Untrusted PR builds must receive read-only access to the `main` cache (or write only to an isolated per-PR namespace), while only protected-branch CI workers hold credentials or signing keys to populate the shared production cache.
- **Hermeticity audits**: Running periodic no-cache rebuilds on a subset of targets and comparing output digests detects nondeterminism before it pollutes developer machines.

## 3. Comparative Summary

| System                 | Addressing Unit                    | Integrity Proof               | Hosting Requirement                     | Primary Strength                                 |
| ---------------------- | ---------------------------------- | ----------------------------- | --------------------------------------- | ------------------------------------------------ |
| Bazel REAPI (AC + CAS) | Per-action digest + blob digest    | CAS digest + AC write auth    | gRPC/HTTP service (e.g. `bazel-remote`) | Fine-grained incremental action caching and RBE  |
| Nix Binary Cache       | Derivation store path (`.narinfo`) | Ed25519 signature + `NarHash` | Static HTTPS / object storage CDN       | Whole-closure toolchain and package caching      |
| Combined Nix + CAS     | Toolchain via Nix, builds via CAS  | Signed Nix + gated AC writes  | Static CDN + gated CI cache             | Hermetic toolchains plus fast incremental builds |

## 4. Design Takeaways for ID

1. **Separate read-only PR consumers from trusted cache publishers**: Never grant untrusted PR jobs write credentials to the shared `main` Action Cache or Nix signing key; allow PRs to read from `main` and write only to ephemeral scoped namespaces.
2. **Pair Nix binary caches with fine-grained incremental caches**: Serve pinned Rust/Node/system toolchains and external dependencies via signed static `.narinfo` caches over HTTPS, and use digest-keyed CAS caching for incremental workspace builds.
3. **Surface cache provenance in build diagnostics**: Record whether each build artifact was locally compiled, substituted from a signed cache, or replayed remotely so release verification remains auditable.

## 5. References

1. [bazelbuild/remote-apis Specification](https://github.com/bazelbuild/remote-apis)
2. [Bazel Remote Caching Documentation](https://bazel.build/remote/caching)
3. [Bazel Remote Execution Overview](https://bazel.build/remote/rbe)
4. [Nix Manual: Binary Cache Substituter](https://nixos.org/manual/nix/stable/package-management/binary-cache-substituter)
5. [buchgr/bazel-remote Repository](https://github.com/buchgr/bazel-remote)
   | System | Addressing Unit | Integrity Proof | Hosting Requirement | Primary Strength |
   | --- | --- | --- | --- | --- |
   | Bazel REAPI (AC + CAS) | Per-action digest + blob digest | CAS digest + AC write auth | gRPC/HTTP service (e.g. `bazel-remote`) | Fine-grained incremental action caching and RBE |
   | Nix Binary Cache | Derivation store path (`.narinfo`) | Ed25519 signature + `NarHash` | Static HTTPS / object storage CDN | Whole-closure toolchain and package caching |
   | Combined Nix + CAS | Toolchain via Nix, builds via CAS | Signed Nix + gated AC writes | Static CDN + gated CI cache | Hermetic toolchains plus fast incremental builds |
