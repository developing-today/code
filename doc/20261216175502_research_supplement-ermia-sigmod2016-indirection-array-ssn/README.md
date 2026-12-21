# Research Supplement: ERMIA (SIGMOD 2016) -- Memory-Optimized OLTP with Indirection Array and Serial Safety Net

- **Track / Cells**: Track A (`A346`-`A348`)
- **Batch**: `21513-b261`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

ERMIA (Kangnyeon Kim, Tianzheng Wang, Ryan Johnson, and Ippokratis Pandis, SIGMOD 2016) is a memory-optimized MVCC OLTP engine designed specifically for **heterogeneous workloads** (mixing short read/write OLTP transactions with long-running read-only or analytical scans) on many-core servers. Instead of pure optimistic concurrency control (which suffers high abort rates on long read-mostly or contended transactions), ERMIA pairs Snapshot Isolation (SI) with a latch-free **Serial Safety Net (SSN)** certifier, an **indirection array** separating stable logical record IDs (OIDs) from physical version chains, and **epoch-based resource management**.

## 2. Core Architectural Components

1. **Indirection Array (OID-to-Version Decoupling)**:
   - Secondary indexes map keys to stable logical object identifiers (OIDs) rather than raw physical memory pointers.
   - An indirection array maps each OID to the head of its MVCC version chain. Updating a record creates a new version and atomically swings the OID's indirection entry without touching any secondary indexes, avoiding write amplification and index maintenance overhead.
2. **Snapshot Isolation + Serial Safety Net (`SI+SSN`)**:
   - Base Snapshot Isolation provides non-blocking reads for heterogeneous scans but permits write-skew anomalies.
   - ERMIA upgrades SI to full serializability using **Serial Safety Net (SSN)** (detailed further in Wang et al., VLDBJ 26(4)): each transaction tracks compact predecessor (`pstamp`) and successor (`sstamp`) watermarks to detect dangerous dependency cycles cheaply at commit time.
   - The reference engine builds three comparable executables (`ermia_SI`, `ermia_SI_SSN`, and `ermia_SSI`), and subsequent evaluations (CCBench) highlight latch-free SSN validation and integrated `pstamp`/`sstamp` metadata to eliminate critical-section bottlenecks.
3. **Epoch-Based Resource Management, Huge Pages, and Recovery**:
   - ERMIA allocates memory pools via `mmap` with `MAP_HUGETLB` (2 MiB huge pages, `libnuma`-aware) and reclaims obsolete MVCC versions safely once active transaction epochs advance past version visibility windows.
   - Recovery supports configurable warm-up strategies (`eager` full reload, `lazy` background reload, or `none` on-demand reload) alongside checkpointing and phantom protection (`-phantom_prot`).

## 3. Architectural Trade-Offs

- **Strengths**: Excels on mixed OLTP + read-mostly/analytical workloads where pure OCC engines (like Silo) repeatedly abort long readers; indirection array decouples version GC and updates from secondary indexes.
- **Costs**: Adds one pointer indirection on record access and requires careful log-flush scaling (kernel mutex contention on `tmpfs`/disk log flushes above ~30 threads) and GC throughput tuning so version chains stay short.

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216175502_research_supplement-ermia-sigmod2016-indirection-array-ssn/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- SFU DIS Lab ERMIA reference implementation and SIGMOD 2016 / VLDBJ bibliography: `https://github.com/sfu-dis/ermia`
- CCBench empirical analysis of in-memory concurrency control protocols (ERMIA latch-free SSN, `pstamp`/`sstamp`, version reuse): `https://arxiv.org/html/2009.11558v2`
