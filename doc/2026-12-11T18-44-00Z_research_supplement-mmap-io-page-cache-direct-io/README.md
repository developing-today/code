# Research Supplement: Memory-Mapped I/O, Page Cache Thrashing, and Direct I/O Trade-offs (Track D: D37-D39)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track D (D37 CIDR 2022 mmap storage hazards including TLB shootdowns, silent writes, and SIGBUS, D38 Rust memmap2 safety and concurrent mutation UB risks, D39 madvise tuning and SQLite read-only mmap vs explicit pread/pwrite pools)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Storage engines and search indexes often reach for `mmap` to avoid explicit read/write syscalls and double buffering, yet production databases repeatedly migrate away from writable `mmap`:

1. What concrete failure modes (transactional durability, `SIGBUS` error handling, page-table contention, TLB shootdowns) make writable `mmap` hazardous for transactional storage engines?
2. Why is `memmap2::Mmap::map` marked `unsafe` in Rust, and under what conditions does an external file truncation trigger undefined behavior?
3. Where does read-only `mmap` with `madvise` still outperform explicit `pread`/`pwrite` buffer pools?

## 2. Primary Source Findings

### 2.1 CIDR 2022: Why Databases Avoid Writable `mmap` (D37)

Crotty, Leis, and Pavlo (CIDR 2022) identify four structural problems with `mmap`-backed transactional databases (see [Are You Sure You Want to Use MMAP in Your Database Management System? (CIDR 2022)](https://db.cs.cmu.edu/papers/2022/cidr2022-p13-crotty.pdf)):

- **Transactional safety**: The OS kernel can flush dirty mapped pages to disk at arbitrary times, violating Write-Ahead Logging (WAL) ordering unless the database uses copy-on-write shadow paging (like LMDB) or avoids dirtying mapped pages directly.
- **I/O error handling (`SIGBUS`)**: Read/write errors on a mapped region do not return an `io::Error` - they deliver an asynchronous `SIGBUS` signal that terminates the process unless caught with brittle signal handlers.
- **Page-table lock contention and TLB shootdowns**: When working sets exceed RAM on multi-core hosts, concurrent page faults and evictions contend on kernel virtual-memory locks (`mmap_lock`) and trigger expensive cross-core TLB shootdowns.

### 2.2 Rust `memmap2` Safety and POSIX `mmap`/`madvise` (D38)

In Rust, creating a `&[u8]` slice over a memory-mapped file requires that the underlying bytes never mutate while the immutable reference exists; if another process truncates or overwrites the file on disk, Rust code reading the slice experiences undefined behavior or `SIGBUS` (see [memmap2 Crate Documentation](https://docs.rs/memmap2/latest/memmap2/) and [Linux mmap(2) Manual](https://man7.org/linux/man-pages/man2/mmap.2.html)).

- **Access hints**: For immutable mapped segments, `madvise(2)` hints (`MADV_SEQUENTIAL`, `MADV_RANDOM`, `MADV_WILLNEED`) let the OS tune readahead and avoid thrashing the page cache during full scans (see [Linux madvise(2) Manual](https://man7.org/linux/man-pages/man2/madvise.2.html)).

### 2.3 SQLite Hybrid Read-Only `mmap` Pattern (D39)

SQLite supports optional memory-mapped reads (`PRAGMA mmap_size`) strictly for reading while continuing to route writes through standard file descriptors and WAL framing, capping the mapped region and falling back gracefully to `pread` beyond the cap (see [SQLite Memory-Mapped I/O Documentation](https://www.sqlite.org/mmap.html)).

## 3. Comparative Summary

| I/O Strategy                            | Crash / WAL Control         | I/O Error Handling            | Multi-Core Scaling (> RAM) | Best Fit in ID                             |
| --------------------------------------- | --------------------------- | ----------------------------- | -------------------------- | ------------------------------------------ |
| Writable `mmap`                         | Poor (unless CoW like LMDB) | `SIGBUS` signal               | Degrades (TLB shootdowns)  | Avoid for mutable journals                 |
| Read-only `mmap` (immutable files)      | N/A (immutable)             | `SIGBUS` on disk error        | Fast when hot in RAM       | Immutable content-addressed index segments |
| Explicit `pread`/`pwrite` + buffer pool | Full WAL ordering           | Normal `Result<_, io::Error>` | Predictable, no TLB thrash | Primary mutable journals and WAL writes    |

## 4. Design Takeaways for ID

1. **Use explicit file I/O for all mutable journals and WAL commits**: Keep crash-recovery ordering and `io::Error` handling deterministic by writing through explicit file descriptors with `fsync`/`fdatasync` barriers rather than writable `mmap`.
2. **Restrict `mmap` to immutable, process-owned read-only segments**: When using `memmap2` for large read-only search indexes or pack trailers, enforce write-once rename-into-place semantics so no concurrent writer can mutate or truncate a live mapping.
3. **Benchmark working sets both inside and above RAM**: Never evaluate storage I/O solely on warm-cache microbenchmarks; test with memory limits (`cgroup` / `madvise(MADV_DONTNEED)`) to expose page-cache thrashing early.

## 5. References

1. [Are You Sure You Want to Use MMAP in Your Database Management System? (CIDR 2022)](https://db.cs.cmu.edu/papers/2022/cidr2022-p13-crotty.pdf)
2. [memmap2 Crate Documentation](https://docs.rs/memmap2/latest/memmap2/)
3. [Linux Programmer's Manual: mmap(2)](https://man7.org/linux/man-pages/man2/mmap.2.html)
4. [Linux Programmer's Manual: madvise(2)](https://man7.org/linux/man-pages/man2/madvise.2.html)
5. [SQLite Memory-Mapped I/O Documentation](https://www.sqlite.org/mmap.html)
   | I/O Strategy | Crash / WAL Control | I/O Error Handling | Multi-Core Scaling (> RAM) | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | Writable `mmap` | Poor (unless CoW like LMDB) | `SIGBUS` signal | Degrades (TLB shootdowns) | Avoid for mutable journals |
   | Read-only `mmap` (immutable files) | N/A (immutable) | `SIGBUS` on disk error | Fast when hot in RAM | Immutable content-addressed index segments |
   | Explicit `pread`/`pwrite` + buffer pool | Full WAL ordering | Normal `Result<_, io::Error>` | Predictable, no TLB thrash | Primary mutable journals and WAL writes |
