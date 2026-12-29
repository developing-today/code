# Content-Defined Chunking (FastCDC), Deduplication, and Packfile Layouts

- **Workstream**: `#21513` (Refs `#18437`, `#20785`)
- **Track / Cells**: Track B (`B49`, `B50`, `B51`)
- **Status**: Additive research supplement (touches no frozen `2026-12-02` track records)
- **Producer seat / batch**: `code-producer-seat` / `21513-b37`
- **Date (UTC)**: `2026-12-11T23:59:00Z`

## 1. Purpose and Scope

Content-addressed blob stores solve immutability and integrity, but naive whole-file hashing duplicates entire payloads when a single byte is inserted near the start of a large document, media file, or archive. This supplement synthesizes content-defined chunking (FastCDC), packfile aggregation (Git, Restic), and BLAKE3 verified blob streaming (`iroh-blobs`) to guide storage efficiency and incremental sync in `pkgs/id`.

## 2. Primary Precedents and Mechanisms

### B49: Content-Defined Chunking and FastCDC Normalization

- **Why Fixed-Size Chunking Fails on Insertions**: Fixed-offset chunking shifts every subsequent chunk boundary after a byte insertion or deletion, collapsing deduplication ratios to near zero.
- **FastCDC (USENIX ATC '16)**: Xia et al. replaced expensive Rabin fingerprinting with a Gear-based rolling hash, added minimum-chunk cut-point skipping, and introduced _normalized chunking_ (using a stricter bitmask before the target average size and a looser mask after) to tighten chunk-size variance while increasing throughput by an order of magnitude ([FastCDC USENIX ATC '16](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia)).
- **Rust Implementation**: `fastcdc-rs` implements both the 2016 and 2020 FastCDC variants in pure Rust with configurable `min_size`, `avg_size`, and `max_size` parameters and streaming iterator APIs ([fastcdc-rs](https://github.com/nlfiedler/fastcdc-rs)).

### B50: Packfiles, Delta Chains, and Small-Object Amortization

- **Git Packfiles**: Storing thousands of small loose blobs wastes filesystem inodes and hurts sequential I/O. Git aggregates objects into immutable `.pack` files paired with sorted `.idx` fanout tables and optional delta-compressed entries (`OBJ_OFS_DELTA`, `OBJ_REF_DELTA`), keeping random-access lookups `O(log N)` ([Git Packfile Format](https://git-scm.com/docs/pack-format)).
- **Restic Pack Architecture**: Restic combines Rabin/CDC chunking with encrypted pack files (~4-16 MiB) and an in-pack header index so remote object stores see coarse, immutable blobs rather than millions of tiny files, while prune/repack runs asynchronously ([Restic Design References](https://restic.readthedocs.io/en/stable/100_references.html)).
- **Operational Trade-off**: Delta chains maximize compression for closely related text revisions, whereas pure CDC chunk packs avoid delta-chain reconstruction latency and allow independent chunk verification.

### B51: Verified Streaming and Merkle-Chunked Blobs

- **iroh-blobs**: Pairs BLAKE3's binary Merkle tree (Bao verified streaming) with content-addressed blob storage so peers can fetch and verify arbitrary byte ranges incrementally without downloading or hashing the entire file first ([iroh-blobs](https://github.com/n0-computer/iroh-blobs)).
- **Complementarity with CDC**: BLAKE3/Bao provides cryptographic range proofs over fixed 1 KiB chunks for transport integrity, while FastCDC operates at a higher logical layer (e.g., 16-64 KiB average chunks) to deduplicate shifted edits across revisions and archives.

## 3. Comparative Design Matrix

| Technique                      | Boundary Stability on Insert | Random-Access Verification | Small-File Overhead     | Primary Use in ID                 |
| :----------------------------- | :--------------------------- | :------------------------- | :---------------------- | :-------------------------------- |
| Whole-file hash                | None (full re-hash)          | Full file required         | High (1 file per blob)  | Small notes (< 64 KiB)            |
| Fixed-size chunks + BLAKE3/Bao | Poor (boundary shift)        | O(log N) per 1 KiB         | Medium                  | Verified P2P range streaming      |
| FastCDC (Gear rolling hash)    | High (local resync)          | Per-chunk hash             | Medium (needs manifest) | Dedup across edits & backups      |
| Packfile (Git / Restic style)  | Inherits chunking layer      | Index lookup + decompress  | Low (amortized packs)   | Archival snapshots & cold storage |

## 4. Concrete Implications for `pkgs/id`

1. **Size-tiered chunking threshold**: Keep small documents (< 64 KiB) as single atomic BLAKE3 blobs to avoid manifest overhead; engage FastCDC (`min=16 KiB`, `avg=64 KiB`, `max=256 KiB`) for large binary attachments and export archives.
2. **Packfile export format**: Use immutable packfiles with a trailing index and SHA256/BLAKE3 manifest for backup and cold-storage exports so external sync targets do not choke on small-file metadata churn.
3. **Preserve Bao compatibility**: Maintain flat BLAKE3 root hashes on logical blobs even when stored as CDC chunks internally, keeping wire-level compatibility with `iroh-blobs`.

## 5. Primary Sources (Verified HTTP 200)

1. Wen Xia et al., _FastCDC: A Fast and Efficient Content-Defined Chunking Approach for Data Deduplication_ (USENIX ATC '16): https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia
2. Git Documentation, _Git Packfile Format_: https://git-scm.com/docs/pack-format
3. Restic Documentation, _Design & References_: https://restic.readthedocs.io/en/stable/100_references.html
4. Nathan Fiedler, _fastcdc-rs_ (GitHub): https://github.com/nlfiedler/fastcdc-rs
5. n0-computer, _iroh-blobs_ (GitHub): https://github.com/n0-computer/iroh-blobs

- **FastCDC (USENIX ATC '16)**: Xia et al. replaced expensive Rabin fingerprinting with a Gear-based rolling hash, added minimum-chunk cut-point skipping, and introduced _normalized chunking_ (using a stricter bitmask before the target average size and a looser mask after) to tighten chunk-size variance while increasing throughput by an order of magnitude ([FastCDC USENIX ATC '16](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia)).
  | Technique | Boundary Stability on Insert | Random-Access Verification | Small-File Overhead | Primary Use in ID |
  | :--- | :--- | :--- | :--- | :--- |
  | Whole-file hash | None (full re-hash) | Full file required | High (1 file per blob) | Small notes (< 64 KiB) |
  | Fixed-size chunks + BLAKE3/Bao | Poor (boundary shift) | O(log N) per 1 KiB | Medium | Verified P2P range streaming |
  | FastCDC (Gear rolling hash) | High (local resync) | Per-chunk hash | Medium (needs manifest) | Dedup across edits & backups |
  | Packfile (Git / Restic style) | Inherits chunking layer | Index lookup + decompress | Low (amortized packs) | Archival snapshots & cold storage |

1. Wen Xia et al., _FastCDC: A Fast and Efficient Content-Defined Chunking Approach for Data Deduplication_ (USENIX ATC '16): https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia
2. Git Documentation, _Git Packfile Format_: https://git-scm.com/docs/pack-format
3. Restic Documentation, _Design & References_: https://restic.readthedocs.io/en/stable/100_references.html
4. Nathan Fiedler, _fastcdc-rs_ (GitHub): https://github.com/nlfiedler/fastcdc-rs
5. n0-computer, _iroh-blobs_ (GitHub): https://github.com/n0-computer/iroh-blobs
