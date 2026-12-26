# Research Supplement: Facebook Haystack (OSDI 2010) -- Needle Store, In-Core Index & Online Compaction

- **Batch**: `21513-b131` (`code-producer-seat`)
- **Track / Cells**: Track A (`A172`-`A174`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the blob-storage architecture, POSIX metadata bottleneck elimination, compact in-core indexing, and online compaction model from [Finding a Needle in Haystack: Facebook's Photo Storage (Beaver et al., OSDI 2010 Slides)](https://www.usenix.org/events/osdi10/tech/slides/beaver.pdf) and the [OSDI '10 Proceedings](https://www.usenix.org/event/osdi10/tech/full_papers/osdi10_proceedings.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Eliminating the 3-IOP POSIX Metadata Bottleneck

- **Why NAS / POSIX Filesystems Stall on Billions of Small Objects**: Even after sharding directories down to hundreds of images per directory, serving a cold photo from a traditional POSIX filesystem incurs roughly **3 disk operations** per fetch: (1) reading directory metadata, (2) reading the file's inode (~600 bytes per inode, too large to keep billions resident in RAM), and (3) reading the file payload.
- **Append-Only Volumes & Compact In-Core Index**: Haystack Store packs millions of photos ("needles") sequentially into large append-only physical volume files, maintaining an in-memory index of only **32 bytes per photo** (8 bytes per scaled image: 64-bit photo key plus 32-bit offset and 16-bit size per variant, totaling ~5 GB of RAM per 10 TB of images). A read looks up the exact offset and length in RAM and fetches the needle in **~1 disk IOP**.

### 2.2 Three-Component Architecture, Deletes & Online Compaction

- **Haystack Directory, Cache & Store**: **Haystack Directory** maps each logical volume to 3 physical haystack replicas across 3 nodes, generates CDN/Cache/Node URLs (`<Logical volume id, Image id>`), and balances writes across logical volumes and reads across physical replicas.
- **Multiwrite, Soft Delete & Compaction**: Writes append needles to the volume file, flush the volume, asynchronously append index records to the on-disk index file (for fast restart), and update the in-core index. Deletes synchronously set a `DELETED` flag in the needle header and update the in-core index; an infrequent **online compaction** pass copies the volume while skipping deleted and duplicate needles to reclaim space.

## 3. Architecture & Operational Guardrails

| Hazard                                                | Root Cause                                                                                                 | Guardrail                                                                                                      |
| ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| IOPS exhaustion on cold long-tail object reads        | Storing millions of small blobs as individual POSIX files whose inodes overflow kernel dentry/inode caches | Pack immutable blobs into large append-only volume files with a compact in-memory `(key -> offset, len)` index |
| Slow node recovery after Store restart                | Rebuilding the in-core index by scanning multi-terabyte volume files linearly                              | Maintain a compact append-only on-disk index file and replay only the unindexed volume tail on boot            |
| Space amplification from deleted or overwritten blobs | Relying solely on tombstones (`DELETED` flags) without reclamation                                         | Run periodic online compaction copying live needles into fresh volume files and swapping atomically            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Finding a Needle in Haystack: Facebook's Photo Storage (OSDI '10 Slides) -- USENIX](https://www.usenix.org/events/osdi10/tech/slides/beaver.pdf)
- [9th USENIX Symposium on Operating Systems Design and Implementation (OSDI '10) Proceedings -- USENIX](https://www.usenix.org/event/osdi10/tech/full_papers/osdi10_proceedings.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | IOPS exhaustion on cold long-tail object reads | Storing millions of small blobs as individual POSIX files whose inodes overflow kernel dentry/inode caches | Pack immutable blobs into large append-only volume files with a compact in-memory `(key -> offset, len)` index |
  | Slow node recovery after Store restart | Rebuilding the in-core index by scanning multi-terabyte volume files linearly | Maintain a compact append-only on-disk index file and replay only the unindexed volume tail on boot |
  | Space amplification from deleted or overwritten blobs | Relying solely on tombstones (`DELETED` flags) without reclamation | Run periodic online compaction copying live needles into fresh volume files and swapping atomically |
