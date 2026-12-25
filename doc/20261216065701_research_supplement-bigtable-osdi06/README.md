# Research Supplement: Bigtable -- A Distributed Storage System for Structured Data (OSDI 2006) (A316-A318)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track A (`A316`-`A318`)
- **Batch / Seat**: `21513-b239` (`offset-producer-seat`)
- **Primary Sources**:
  - Chang et al., "Bigtable: A Distributed Storage System for Structured Data", OSDI 2006: https://research.google.com/archive/bigtable-osdi06.pdf
  - MIT 6.897 Bigtable Architecture Summary: https://web.mit.edu/6.897/www/essays/bigtable-garthee.pdf

## 1. Data Model and Lexicographic Locality

Bigtable is a sparse, distributed, persistent multi-dimensional sorted map indexed by `(row:string, column:string, time:int64) -> string`:

- **Row keys and locality**: Arbitrary strings ordered lexicographically. Clients exploit key ordering (for example, reversing domain names in web indexing) to colocate related rows on the same tablet for efficient range scans.
- **Single-row atomicity**: Reads and mutations on a single row are atomic regardless of how many columns are read or written, avoiding general multi-row distributed transaction overhead.
- **Timestamps**: 64-bit integers indexing multiple versions of a cell in descending order so the most recent version is read first.

## 2. Building Blocks: GFS, SSTables, and Chubby

- **Immutable SSTables on GFS**: Persistent data and commit logs live in the Google File System (GFS). Each SSTable is a persistent, ordered, immutable sequence of blocks plus a block index supporting point lookups and key-range iteration.
- **LSM-style tablet serving**: Recent mutations are written to a commit log and an in-memory sorted `memtable`. Reads execute over a lexicographically merged view of the `memtable` and immutable SSTables; background compactions flush `memtable` state to SSTables and merge/gc older SSTables while serving continues.
- **Chubby coordination**: Bigtable relies on Chubby (highly available distributed lock service) to ensure at most one active master, store the bootstrap location of the root tablet, and track live tablet servers via exclusive session-bound locks. If a tablet server loses its Chubby lock, it stops serving and attempts to reacquire; if the master deletes the server's lock file, the tablet server terminates. If the master's Chubby session expires, the master kills itself.

## 3. Tablets and Three-Level Location Hierarchy

Tables are dynamically partitioned by row range into **tablets** (approximately `100-200 MB` each by default), which are the unit of distribution and load balancing. Clients bypass the master on the data path by traversing a three-level B+-tree-like hierarchy:

1. A Chubby file holds the location of the **root tablet** (the first tablet of the `METADATA` table, which is never split).
2. The root tablet stores the locations of all other `METADATA` tablets.
3. Each `METADATA` tablet maps `(table id, end row)` to the serving tablet server for user tablets.

## 4. Spec-Gen Design Implications

1. **Data-plane vs. control-plane separation**: Keep the master off the client read/write hot path using cached, self-healing location metadata so master restarts do not stall serving.
2. **Lease-fenced ownership**: Any distributed storage partition owner must fence serving behind an expiring coordination lease and self-terminate on session loss to prevent split-brain writes.
3. **Key-design-first schemas**: Wide-column store specs should explicitly define row-key ordering and prefix design to prevent write hot-spotting while preserving range-scan locality.
