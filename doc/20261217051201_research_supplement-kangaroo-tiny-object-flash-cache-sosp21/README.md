# Kangaroo: Caching Billions of Tiny Objects on Flash (SOSP 2021)

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track A (`A376`-`A378`), Batch `21513-b284`
- **Primary Source**: https://www.pdl.cmu.edu/PDL-FTP/NVM/McAllister-SOSP21.pdf
- **Secondary Source**: https://engineering.fb.com/2021/10/26/core-infra/kangaroo/

## 1. Problem: Tiny Objects Break Both Flash Cache Paradigms

Large-scale web workloads cache billions of tiny objects (for example, ~100-byte median objects or 33-byte tweets) on flash to reduce DRAM cost and backend database load. Prior flash caches fail under tiny-object workloads for opposite reasons:

- **Log-structured (LS) flash caches**: Write sequentially with low write amplification, but require an in-DRAM index entry for every cached object. Even at 30 bits/object or 8-100 B/object, indexing a 1 TB flash drive of ~100 B objects consumes tens to hundreds of gigabytes of DRAM, defeating flash's cost advantage.
- **Set-associative (SA) flash caches**: Eliminate the per-object DRAM index by hashing keys directly to fixed on-flash sets, but admitting a single ~100 B object forces rewriting an entire 4 KB flash page, causing ~40x application-level write amplification (ALWA) and rapid flash wear.

## 2. Hierarchical Architecture: DRAM -> KLog -> KSet

Kangaroo (SOSP 2021 Best Paper) combines both designs into a complementary hierarchy:

1. **Small DRAM Cache**: Buffers recently written keys in memory before probabilistic admission into flash.
2. **KLog (~5% of flash)**: A small on-flash log-structured cache backed by a **partitioned in-DRAM index**. KLog serves as a write-efficient staging area in front of KSet and supports `Lookup`, `Insert`, and `Enumerate-Set`.
3. **KSet (~95% of flash)**: A large on-flash set-associative cache with per-set in-DRAM **Bloom filters** (to avoid unnecessary flash reads on misses) and no per-object DRAM index.

### Lookup Path

Lookups probe sequentially: (1) DRAM cache -> (2a) KLog's partitioned index and (2b) KLog on flash -> (3a) KSet's per-set Bloom filter and (3b) KSet on flash.

### Amortized Flush & Threshold Admission

When an object is evicted from KLog toward KSet, Kangaroo calls `Enumerate-Set` to gather **all objects currently in KLog that hash to the same KSet** and moves them together in one flash write. Under Kangaroo's **threshold admission** policy, objects are admitted from KLog to KSet only when enough hash collisions accumulate in KLog to amortize the KSet page write; otherwise they are dropped rather than amplifying flash writes.

## 3. Empirical Results & Spec-Gen Takeaways

- **Miss-ratio reduction**: On a 7-day Facebook production trace under realistic DRAM and flash-write rate constraints, Kangaroo reduced cache misses by **29%** compared with set-associative caches and by **56%** compared with log-structured caches, while reducing flash writes by ~40% in shadow production testing.
- **Pareto optimality**: Tuning KLog size (~5% of flash), probabilistic DRAM-to-KLog admission, and KLog-to-KSet collision thresholds allows operators to navigate arbitrary DRAM and flash-write budgets.
- **Design pattern**: Pairing a small indexed write-staging log with a large hash-addressed set store resolves the classic memory-vs-write-amplification tension whenever object sizes are far smaller than the storage device's minimum write granularity.
