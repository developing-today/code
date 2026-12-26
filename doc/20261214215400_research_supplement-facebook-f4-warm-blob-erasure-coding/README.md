# Research Supplement: Facebook `f4` Warm BLOB Storage System (OSDI 2014)

- **Batch**: `21513-b176` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A232`-`A234`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Subramanian Muralidhar et al., _"f4: Facebook's Warm BLOB Storage System"_ (11th USENIX OSDI '14, pp. 383-398; [USENIX PDF](https://www.usenix.org/system/files/conference/osdi14/osdi14-paper-muralidhar.pdf), [Papers We Love Record](https://paperswelove.org/papers/f4-facebooks-warm-blob-storage-system-013b996d/), and [Umbrant Paper Review](https://www.umbrant.com/2014/10/29/paper-review-facebook-f4/)), detailing how `f4` complements Haystack for immutable warm BLOBs using nested local Reed-Solomon and cross-datacenter XOR coding.

## 2. Temperature Classification & Haystack-to-`f4` Migration (`A232`)

- **Why Haystack alone is expensive at scale**: Haystack serves hot, write-once BLOBs with at most a single disk seek using ~100 GB log-structured volume files and in-memory indexes, but combining node-level RAID-6 with 3x geographic replication yields an effective replication factor of **3.6x**.
- **99th-percentile IOPS/TB threshold**: Because access and deletion rates drop off sharply with age for most BLOB types (photos stay hot ~3 months; most other types ~1 month; profile photos never cool and stay on Haystack), Facebook migrates locked, immutable ~100 GB volumes to `f4` once a BLOB class's 99th-percentile request rate falls below **20 IOPS/TB** (matching 4 TB drive capacity of ~80 IOPS with acceptable latency).
- **Space savings**: Across >65 PB of warm logical BLOBs reported in 2014, `f4` lowers the effective replication factor from **3.6x** to **2.8x** or **2.1x**.

## 3. Nested Redundancy: Reed-Solomon `(10, 4)` + Geo-XOR (`A233`)

- **Intra-datacenter Reed-Solomon `(10, 4)`**: Within a datacenter cell, `f4` encodes locked BLOB data stripes with `n = 10` data blocks and `k = 4` parity blocks placed across independent racks, tolerating up to 4 concurrent disk, host, or rack failures while keeping cell index files triple-replicated rather than erasure-coded.
- **Cross-datacenter XOR**: To survive an entire datacenter outage without full 3x geo-replication, `f4` combines equivalent blocks from two datacenters via XOR and stores the XOR parity block in a third datacenter.
- **Online vs background recovery**: When a normal read hits a missing block, backoff nodes reconstruct only the requested BLOB subrange online from `n` surviving blocks, while a coordinator/rebuilder repairs missing stripe fragments asynchronously (e.g., a controlled 240 TB / two-host rebuild completed over 3 days with foreground p99 latency rising to 500 ms).

## 4. Immutability & Cryptographic Logical Deletion (`A234`)

- **No physical compaction on `f4`**: Because locked `f4` volumes are strictly immutable and erasure-coded, rewriting 100 GB stripes to reclaim space from rare deletes would be prohibitively expensive.
- **Per-BLOB encryption key deletion**: Each BLOB is encrypted with a unique key stored in an external database; deleting that key renders the BLOB logically deleted and unreadable immediately without touching the coded volume. Because only ~7% of warm data in `f4` is deleted this way, the uncollected space is far smaller than the erasure-coding savings.

## 5. Actionable Engineering Takeaways

1. **Tier storage by measured 99th-percentile IOPS/TB rather than raw object age alone**: Keeps perpetually hot classes (like profile pictures) on replicated tiers while moving truly warm volumes to erasure-coded tiers.
2. **Separate metadata/index redundancy from bulk payload erasure coding**: Triple-replicating small index files preserves single-seek lookup latency while Reed-Solomon + geo-XOR compresses the bulk storage footprint.
3. **Treat failure-domain placement as a first-class invariant alongside erasure-code parameters**: `RS(10, 4)` only delivers rack/host fault tolerance when placement and rebuilders enforce independent rack assignment.

## 6. References

- [USENIX OSDI '14: Muralidhar et al., _f4: Facebook's Warm BLOB Storage System_ (PDF)](https://www.usenix.org/system/files/conference/osdi14/osdi14-paper-muralidhar.pdf)
- [Papers We Love: _f4: Facebook's Warm BLOB Storage System_](https://paperswelove.org/papers/f4-facebooks-warm-blob-storage-system-013b996d/)
- [Umbrant: Paper Review -- Facebook `f4`](https://www.umbrant.com/2014/10/29/paper-review-facebook-f4/)
  This supplement synthesizes Subramanian Muralidhar et al., _"f4: Facebook's Warm BLOB Storage System"_ (11th USENIX OSDI '14, pp. 383-398; [USENIX PDF](https://www.usenix.org/system/files/conference/osdi14/osdi14-paper-muralidhar.pdf), [Papers We Love Record](https://paperswelove.org/papers/f4-facebooks-warm-blob-storage-system-013b996d/), and [Umbrant Paper Review](https://www.umbrant.com/2014/10/29/paper-review-facebook-f4/)), detailing how `f4` complements Haystack for immutable warm BLOBs using nested local Reed-Solomon and cross-datacenter XOR coding.
- [USENIX OSDI '14: Muralidhar et al., _f4: Facebook's Warm BLOB Storage System_ (PDF)](https://www.usenix.org/system/files/conference/osdi14/osdi14-paper-muralidhar.pdf)
- [Papers We Love: _f4: Facebook's Warm BLOB Storage System_](https://paperswelove.org/papers/f4-facebooks-warm-blob-storage-system-013b996d/)
