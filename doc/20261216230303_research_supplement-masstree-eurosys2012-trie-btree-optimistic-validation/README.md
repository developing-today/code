# Masstree (EuroSys 2012): Cache-Crafty Trie of B+-Trees and Optimistic Hand-Over-Hand Validation

- **Track / Matrix Cells**: Track A (`A361`-`A363`)
- **Batch**: `21513-b272` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [Mao, Kohler, Morris -- Cache Craftiness for Fast Multicore Key-Value Storage (EuroSys 2012, MIT PDOS PDF)](https://pdos.csail.mit.edu/papers/masstree:eurosys12.pdf)
  - [MIT CSAIL PDOS Publications](https://pdos.csail.mit.edu/publications/)

## 1. Data Structure: Trie of 8-Byte-Slice B+-Trees

Masstree (Mao, Kohler, and Morris, ACM EuroSys 2012) is an in-memory, SMP-oriented key-value store supporting arbitrary-length byte-string keys with ordered operations (`getc`, `putc`, `remove`, and `getrangec`). Rather than storing full variable-length keys inside a single B+-tree (which wastes cache lines on shared prefixes and complicates comparisons), Masstree organizes keys as a **trie of B+-trees**, where each layer `h` indexes a fixed 8-byte key slice (`uint64_t` comparisons).

Three structural invariants keep keys as close to the root as possible:

1. Keys shorter than `8h + 8` bytes reside at layer `<= h`.
2. All keys stored in the same layer-`h` B+-tree share the exact same `8h`-byte prefix.
3. Any two keys sharing a prefix are stored at least as deep as their shared prefix length requires.

New sub-layer B+-trees are created lazily on insertion only when needed to preserve invariants, and empty sub-trees are reclaimed on removal.

## 2. Lock-Free Reads via Version Counters and Hand-Over-Hand Validation

Writers lock individual border/interior nodes while readers execute completely lock-free using per-node version words containing `locked`, `inserting`, `splitting`, and `deleted` flags alongside separate `vinsert` and `vsplit` counters:

- **Hand-Over-Hand Validation (`findborder`)**: While descending from parent `A` to child `B`, a reader loads `B`'s stable version (`stableversion(B)`) _before_ re-checking `A`'s version. If `A` changed concurrently, the reader retries, guaranteeing that a concurrent split of `B` cannot hide a target key `X`.
- **Differentiated Retry Granularity**: Concurrent **inserts** into a border node only bump `vinsert` and trigger a local node re-read (or B-link `next` traversal if a key moved right), whereas concurrent **splits** bump `vsplit` and force a root retry of the current layer. Because wide B+-tree fanout makes splits rare, readers rarely restart from the root.

## 3. Systems Design Takeaways

- Fixed-width 8-byte key slices turn variable-length prefix comparisons into single-register integer comparisons while preserving B+-tree range-scan locality and cache-line efficiency.
- Separating `vinsert` from `vsplit` in optimistic node versions prevents routine leaf inserts from cascading into full-tree reader retries under skewed multicore write workloads.
- **Hand-Over-Hand Validation (`findborder`)**: While descending from parent `A` to child `B`, a reader loads `B`'s stable version (`stableversion(B)`) _before_ re-checking `A`'s version. If `A` changed concurrently, the reader retries, guaranteeing that a concurrent split of `B` cannot hide a target key `X`.
