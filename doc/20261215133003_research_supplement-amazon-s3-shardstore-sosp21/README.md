# Amazon S3 ShardStore (SOSP 2021): Extent-Based Storage Architecture and Lightweight Formal Validation

- **Batch**: `21513-b207` (Track A, items `A274`-`A276`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [Amazon Science -- Using Lightweight Formal Methods to Validate a Key-Value Storage Node in Amazon S3 (SOSP 2021)](https://www.amazon.science/publications/using-lightweight-formal-methods-to-validate-a-key-value-storage-node-in-amazon-s3)
  - [Paper PDF -- Bornholt et al., SOSP 2021](https://bkragl.github.io/papers/sosp2021.pdf)
  - [Amazon Science Blog -- SOSP 2021 Best Paper on Automated Reasoning](https://www.amazon.science/blog/aws-team-wins-best-paper-award-for-work-on-automated-reasoning)

## 1. Per-Disk Key-Value Storage and Extent Layout (`A274`)

ShardStore is Amazon S3's Rust-based storage node implementation (~40,000 lines of Rust at SOSP 2021 publication) that manages object shard data across multi-HDD storage hosts.

- **Isolated disk failure domains**: Each physical HDD runs an independent key-value store instance; a shared RPC interface routes client operations to the target disk by shard ID.
- **LSM index with out-of-tree chunk extents**: ShardStore uses a log-structured merge tree (LSM tree) to index object chunk locations while storing chunk payloads outside the tree in contiguous disk regions called extents (tens of thousands of extents per disk), reducing write amplification.
- **Sequential extent writes**: Writes within an extent are strictly sequential and tracked by a write pointer; an extent cannot be overwritten in place until a reset operation returns the write pointer to the start of the extent after garbage collection.

## 2. Soft-Updates Dependency Tracking and Crash Consistency (`A275`)

To avoid write-ahead log (WAL) redirection overhead while preserving crash consistency across arbitrary writeback orderings, ShardStore employs a soft-updates-style dependency graph for on-disk metadata and chunk persistence.

- **Consistency and durability properties**: Validation decomposes crash behavior into two core guarantees:
  1. **Persistence**: Once an operation's dependency is persisted, its effect must remain visible after a crash and recovery.
  2. **Forward progress**: On a clean, non-crash shutdown, every pending operation dependency must be persisted.
- **Coarse-grained vs. block-level crash modeling**: Testing crash points at coarse boundaries (index flush / reboot) uncovered crash-consistency bugs efficiently; finer-grained block-level crash injection exploded the state space and slowed execution without uncovering additional bugs in their evaluation.

## 3. Decomposed Lightweight Formal Validation Suite (`A276`)

Rather than attempting monolithic full-program theorem proving, the ShardStore team decomposed correctness into three complementary lenses backed by an executable reference model:

| Execution Lens           | Property Checked                                         | Primary Technique                                                                                   |
| ------------------------ | -------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Sequential, crash-free   | Direct equivalence to reference model                    | Property-based testing + failure injection (tens of millions of random sequences before deployment) |
| Sequential, with crashes | Weaker post-crash equivalence (durability + consistency) | Crash-extended reference model checking persistence and forward progress                            |
| Concurrent, crash-free   | Linearizability across thread interleavings              | Stateless model checking in Rust via Shuttle (and Loom for small units)                             |

- **Serialization safety**: Fuzzing and targeted verification were applied to on-disk serialization code to establish panic freedom under malformed inputs.
- **Production impact and maintainability**: The lightweight methodology prevented 16 issues from reaching production (including subtle crash-consistency and concurrency defects), and non-formal-methods software engineers authored 18% of the specifications as ShardStore evolved.

## 4. Engineering Takeaways for Storage & Spec-Gen Systems

- Separate functional API equivalence, crash durability, and concurrent linearizability into distinct harnesses so each tool operates in a tractable state space.
- Pair executable reference models with code-coverage tracking so newly added APIs and failure paths do not silently escape validation.
  | Execution Lens | Property Checked | Primary Technique |
  | --- | --- | --- |
  | Sequential, crash-free | Direct equivalence to reference model | Property-based testing + failure injection (tens of millions of random sequences before deployment) |
  | Sequential, with crashes | Weaker post-crash equivalence (durability + consistency) | Crash-extended reference model checking persistence and forward progress |
  | Concurrent, crash-free | Linearizability across thread interleavings | Stateless model checking in Rust via Shuttle (and Loom for small units) |
