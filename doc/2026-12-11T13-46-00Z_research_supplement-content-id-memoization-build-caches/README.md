# Research Supplement: Content-Addressed Memoization and Incremental Build Caches (Track G: G22-G24)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track G (G22 Salsa incremental query recomputation, G23 BLAKE3 tree hashing and Bazel Remote Caching action digests, G24 Build Systems a la Carte and Nix content-addressed store derivations)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement examines how incremental computation frameworks and content-addressed build caches avoid redundant work across repeated runs while preserving deterministic outputs. In the context of ID build and authoring pipelines, three design questions guide the comparison:

1. How does fine-grained dependency tracking with early cutoff (Salsa) bound recomputation when an input changes in a way that leaves intermediate outputs unchanged?
2. How do cryptographic tree digests (BLAKE3) and action-cache protocols (Bazel Remote Caching) separate input-fingerprint lookup from artifact storage?
3. How do build-system scheduling models (Build Systems a la Carte) and content-addressed store derivations (Nix) handle shallow versus deep verification and cache eviction?

## 2. Primary Source Findings

### 2.1 Salsa Incremental Query Framework (G22)

The Salsa framework models computation as a graph of pure, memoized queries backed by a revision counter (see [Salsa Framework Documentation](https://salsa-rs.github.io/salsa/)). Each query records the set of input queries it read during its last execution, along with two timestamps: `changed_at` (the revision in which the query's output value actually changed) and `verified_at` (the latest revision in which the query was confirmed up to date).

Key architectural properties relevant to ID pipelines:

- **Early cutoff (backdating)**: When an upstream input changes, dependent queries re-execute, but if a query produces a result equal to its previously memoized value, its `changed_at` revision stays at the older revision. Downstream consumers whose dependencies all have `changed_at <= consumer.verified_at` skip re-execution altogether.
- **Durability tiers**: Inputs are grouped by expected change frequency (for example, low-durability user edits versus high-durability standard library definitions). Checking a single durability revision counter avoids traversing thousands of stable leaf inputs on every edit.
- **Cycle handling and determinism**: Queries remain deterministic functions of their inputs, allowing memoized tables to be validated without hidden side effects.

### 2.2 BLAKE3 Tree Hashing and Bazel Remote Caching (G23)

Content-addressed caches depend on fast, collision-resistant hashing of both small metadata envelopes and large binary artifacts. BLAKE3 uses a Merkle tree over 1 KiB chunks with SIMD parallelism, enabling high throughput on single files and incremental verification of subtrees (see [BLAKE3 Official Repository](https://github.com/BLAKE3-team/BLAKE3)).

Bazel's Remote Caching architecture splits caching into two complementary stores (see [Bazel Remote Caching](https://bazel.build/remote/caching)):

- **Content-Addressable Storage (CAS)**: Stores immutable file blobs and directory trees keyed strictly by their cryptographic digest and byte length.
- **Action Cache (AC)**: Maps a canonical `Action` digest (covering the command line, environment variables, input root Merkle digest, and platform properties) to an `ActionResult` pointing to output digests stored in the CAS.

Operational implications:

- **Input completeness**: Any undeclared input (wall-clock time, host locale, unpinned tool binary, or unsorted directory listing) causes either spurious cache misses or silent cross-machine contamination.
- **Read-through vs. remote-download-minimal**: Build clients can fetch only the `ActionResult` metadata and download CAS blobs lazily when a local tool actually reads the file, reducing network bandwidth on large graphs.

### 2.3 Build Systems a la Carte and Nix Content-Addressed Store (G24)

The taxonomy in _Build Systems a la Carte_ classifies incremental systems along two orthogonal axes: **scheduling order** (topological, restarting, or suspending) and **rebuilder strategy** (dirty-bit, verifying traces, constructive traces, or deep constructive traces) (see [Build Systems a la Carte](https://www.microsoft.com/en-us/research/publication/build-systems-la-carte/)).

- **Verifying traces** (used by Shake and Salsa) store hashes of dependencies and outputs to decide whether a local artifact can be reused without re-running the task.
- **Constructive traces** (used by Bazel and Buck) store the actual output artifacts keyed by dependency hashes, enabling shared remote caches across developers and CI workers.

The Nix store complements this model at the package and toolchain level through `nix store` commands and store paths derived from cryptographic hashes of build inputs or outputs (see [Nix Manual: nix store](https://nixos.org/manual/nix/stable/command-ref/new-cli/nix3-store.html)). Input-addressed derivations hash the build recipe and input store paths, whereas content-addressed derivations hash the resulting output nar archive, enabling early cutoff across downstream rebuilds when a dependency change yields byte-identical artifacts.

## 3. Comparative Summary

| System / Model                                 | Primary Keying Mechanism                                     | Early Cutoff Support                              | Shared Remote Reuse             | Primary Failure Mode                                        |
| ---------------------------------------------- | ------------------------------------------------------------ | ------------------------------------------------- | ------------------------------- | ----------------------------------------------------------- |
| Salsa                                          | Query ID + revision timestamps (`changed_at`, `verified_at`) | Yes (value equality backdating)                   | Local in-process memo table     | Non-deterministic query or unmodeled external state         |
| BLAKE3 + Bazel AC/CAS                          | Canonical action digest -> CAS Merkle tree digests           | Partial (downstream sees identical output digest) | Yes (CAS + Action Cache)        | Undeclared environment inputs or CAS garbage collection lag |
| Build Systems a la Carte (Constructive Traces) | Task key + dependency hash vector                            | Yes (when trace matches output hash)              | Yes (shared trace store)        | Dynamic dependency discovery ordering bugs                  |
| Nix Store                                      | Input-addressed or content-addressed store path hash         | Yes (content-addressed derivations)               | Yes (binary cache substituters) | Impure sandbox leaks or missing fixed-output hashes         |

## 4. Design Takeaways for ID Build and Authoring Pipelines

1. **Separate fine-grained in-process memoization from coarse-grained remote caching**: Use Salsa-style revision tracking with durability tiers for interactive editor feedback (millisecond latency), and reserve Bazel/Nix-style CAS + Action Cache lookups for coarse compilation, asset bundling, and verification stages.
2. **Adopt canonical Merkle digests for input trees**: Hashing directory trees with a tree hash such as BLAKE3 allows fast local change detection and clean separation between metadata envelopes and large binary payloads.
3. **Track early cutoff explicitly**: Comparing output digests before invalidating downstream stages prevents formatting edits, comment changes, or benign dependency bumps from triggering full downstream rebuilds.
4. **Enforce hermetic action descriptors**: Every cached build action benefits from an explicit manifest of tool versions, sorted input file digests, and normalized environment variables so cache hits remain reproducible across workstations and CI.

## 5. References

1. [Salsa Framework Documentation](https://salsa-rs.github.io/salsa/)
2. [BLAKE3 Official Repository](https://github.com/BLAKE3-team/BLAKE3)
3. [Bazel Remote Caching](https://bazel.build/remote/caching)
4. [Build Systems a la Carte](https://www.microsoft.com/en-us/research/publication/build-systems-la-carte/)
5. [Nix Manual: nix store](https://nixos.org/manual/nix/stable/command-ref/new-cli/nix3-store.html)
   The taxonomy in _Build Systems a la Carte_ classifies incremental systems along two orthogonal axes: **scheduling order** (topological, restarting, or suspending) and **rebuilder strategy** (dirty-bit, verifying traces, constructive traces, or deep constructive traces) (see [Build Systems a la Carte](https://www.microsoft.com/en-us/research/publication/build-systems-la-carte/)).
   | System / Model | Primary Keying Mechanism | Early Cutoff Support | Shared Remote Reuse | Primary Failure Mode |
   | --- | --- | --- | --- | --- |
   | Salsa | Query ID + revision timestamps (`changed_at`, `verified_at`) | Yes (value equality backdating) | Local in-process memo table | Non-deterministic query or unmodeled external state |
   | BLAKE3 + Bazel AC/CAS | Canonical action digest -> CAS Merkle tree digests | Partial (downstream sees identical output digest) | Yes (CAS + Action Cache) | Undeclared environment inputs or CAS garbage collection lag |
   | Build Systems a la Carte (Constructive Traces) | Task key + dependency hash vector | Yes (when trace matches output hash) | Yes (shared trace store) | Dynamic dependency discovery ordering bugs |
   | Nix Store | Input-addressed or content-addressed store path hash | Yes (content-addressed derivations) | Yes (binary cache substituters) | Impure sandbox leaks or missing fixed-output hashes |
