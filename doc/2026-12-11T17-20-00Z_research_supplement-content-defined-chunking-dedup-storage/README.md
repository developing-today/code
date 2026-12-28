# Research Supplement: Content-Defined Chunking, Deduplication, and Pack-File Storage (Track B: B34-B36)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track B (B34 FastCDC Gear-hash rolling chunking and normalized chunking, B35 Restic and Borg pack-file indexing and mark-and-sweep garbage collection, B36 Rust fastcdc integration and convergent encryption boundaries)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID stores versioned documents, media assets, and collaborative snapshots where small edits near the front of a file would invalidate every downstream block under fixed-size chunking:

1. How does FastCDC replace Rabin fingerprinting with Gear hashing and normalized chunking to deliver high-throughput variable-length chunk boundaries?
2. How do deduplicated backup stores such as Restic and Borg organize pack files, chunk indexes, and reference-safe garbage collection without corrupting concurrent readers?
3. How can ID integrate pure-Rust FastCDC chunking with content-addressed blob storage while managing convergent-encryption leakage risks?

## 2. Primary Source Findings

### 2.1 FastCDC Gear Hashing and Normalized Chunking (B34)

FastCDC (USENIX ATC 2016) replaces polynomial Rabin rolling hashes with a simpler table-driven Gear hash, adds cut-point skipping below the minimum chunk size, and applies normalized chunking (using a stricter mask below the target average size and a looser mask above it) to tighten chunk-size variance while increasing throughput by roughly 3x to 10x over Rabin-based CDC (see [FastCDC USENIX ATC 2016](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia)).

- **Boundary-shift resilience**: Because chunk boundaries depend only on local byte windows rather than file offsets, inserting or deleting bytes at the start of an archive or media file only changes the surrounding one or two chunks.
- **Tunable min/avg/max bounds**: Bounding chunk sizes (for example 8 KiB min, 32 KiB avg, 128 KiB max) caps both per-chunk metadata overhead and worst-case retransmission granularity.

### 2.2 Pack-File Indexing and Reference-Safe GC (B35)

Production deduplicated stores separate immutable content packs from mutable index and snapshot metadata (see [Restic Design and References](https://restic.readthedocs.io/en/stable/100_references.html) and [BorgBackup Data Structures](https://borgbackup.readthedocs.io/en/stable/internals/data-structures.html)).

- **Pack aggregation**: Storing millions of 32 KiB chunks as individual files exhausts filesystem inodes and object-store PUT/LIST budgets; packing encrypted chunks into multi-megabyte immutable pack blobs with trailing headers amortizes I/O and object-store API costs.
- **Two-phase garbage collection**: Safe pruning walks live snapshot roots to mark referenced chunk IDs, repacks partially live pack files into fresh packs, updates indexes, and only then deletes unreferenced packs, ensuring crash-safety without losing shared chunks.

### 2.3 Rust `fastcdc` and Encryption Boundaries (B36)

The pure-Rust `fastcdc` crate implements both the 2016 and 2020 FastCDC variants with streaming iterators and zero-copy slice chunking suitable for ID's Rust workspace (see [fastcdc-rs Repository](https://github.com/nlfiedler/fastcdc-rs) and [fastcdc Crate Documentation](https://docs.rs/fastcdc/latest/fastcdc/)).

- **Per-space keyed chunking and encryption**: Deterministic chunk keys across untrusted tenants leak whether two users hold identical plaintext chunks (confirmation-of-a-file attacks). Keying the chunk encryption (and optionally salting the chunker or keeping dedup scoped strictly to a single encrypted space) preserves deduplication across versions inside a space without leaking cross-tenant content existence.

## 3. Comparative Summary

| Mechanism                    | Throughput        | Boundary Shift Resilience      | Cross-Version Dedup      | Primary Trade-off                          |
| ---------------------------- | ----------------- | ------------------------------ | ------------------------ | ------------------------------------------ |
| Fixed-size blocks            | Very high         | Poor (shifts all later blocks) | Low on insertions        | Simple offset indexing                     |
| Rabin CDC                    | Moderate          | High                           | High                     | Higher CPU cost per byte                   |
| FastCDC (Gear + normalized)  | High (multi-GB/s) | High                           | High with tight variance | Requires pack aggregation for small chunks |
| Space-scoped encrypted packs | High              | High                           | High within space        | No cross-tenant dedup (by design)          |

## 4. Design Takeaways for ID

1. **Use FastCDC for mutable or versioned large blobs**: Apply space-scoped FastCDC (e.g., 16 KiB min / 64 KiB avg / 256 KiB max) to large attachments and snapshot exports while keeping small structured records in the primary journal.
2. **Aggregate small chunks into immutable pack blobs**: Pack chunks above a threshold into multi-megabyte immutable segments with an index trailer so local disks and S3/R2 object buckets avoid small-object amplification.
3. **Scope deduplication strictly within a single cryptographic trust domain**: Never deduplicate plaintext hashes across separate spaces or unshared users; derive chunk AEAD keys from the space epoch secret.

## 5. References

1. [FastCDC: A Fast and Efficient Content-Defined Chunking Approach (USENIX ATC 2016)](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia)
2. [Restic Design and References](https://restic.readthedocs.io/en/stable/100_references.html)
3. [BorgBackup Internals: Data Structures](https://borgbackup.readthedocs.io/en/stable/internals/data-structures.html)
4. [nlfiedler/fastcdc-rs Repository](https://github.com/nlfiedler/fastcdc-rs)
5. [fastcdc Crate Documentation](https://docs.rs/fastcdc/latest/fastcdc/)
   | Mechanism | Throughput | Boundary Shift Resilience | Cross-Version Dedup | Primary Trade-off |
   | --- | --- | --- | --- | --- |
   | Fixed-size blocks | Very high | Poor (shifts all later blocks) | Low on insertions | Simple offset indexing |
   | Rabin CDC | Moderate | High | High | Higher CPU cost per byte |
   | FastCDC (Gear + normalized) | High (multi-GB/s) | High | High with tight variance | Requires pack aggregation for small chunks |
   | Space-scoped encrypted packs | High | High | High within space | No cross-tenant dedup (by design) |
