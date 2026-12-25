# Sprite LFS -- The Design and Implementation of a Log-Structured File System (SOSP 1991 / TOCS 1992)

- **Track / Cells**: Track A (`A451`, `A452`, `A453`)
- **Primary Source**: M. Rosenblum and J. K. Ousterhout, "The Design and Implementation of a Log-Structured File System," _Proceedings of the 13th ACM SOSP_ (1991) and _ACM Transactions on Computer Systems_ 10(1), pp. 26-52 (Feb. 1992): https://web.stanford.edu/~ouster/cgi-bin/papers/lfs.pdf

## Core Insight: Write-Dominated Disk Workloads

Rosenblum and Ousterhout observed three converging trends: CPU speeds were outpacing mechanical disk seek times, rapidly growing main-memory file caches were absorbing most read traffic, and office/engineering workloads were dominated by small files. Traditional in-place file systems (like Unix FFS) spent roughly 95% of disk time seeking on small-file writes, utilizing only 5-10% of raw disk bandwidth.

**Sprite LFS** resolves this by treating the entire disk as a single **append-only sequential log**: all modified data blocks, inodes, and directory metadata are buffered in memory and flushed in large sequential transfers, achieving ~70% of raw disk write bandwidth even after accounting for space reclamation overhead.

### 1. Indexing Without Fixed Inode Locations

- **Inode Map (`imap`)**: Because every write appends a new copy of an inode to the log head, inodes no longer reside at fixed disk addresses. LFS maintains an **inode map** translating each inode number to its current disk address.
- **Checkpoint Region**: The inode map itself is written to the log in blocks; a small fixed-location **checkpoint region** stores the addresses of the current inode map blocks (and is kept cached in memory during normal operation).

### 2. Free-Space Management: Segments & Cost-Benefit Cleaning

- **Segmented log**: Disk space is divided into fixed-size **segments** (e.g., 512 KB or 1 MB). As files are overwritten or deleted, older segments become fragmented with dead blocks.
- **Segment cleaner**: Reads several fragmented segments, identifies live blocks via per-segment summary blocks, compacts live data into new full segments, and frees the old segments.
- **Cost-benefit policy**: Rather than greedy cleaning (always picking the lowest-utilization segment), Sprite LFS ranks segments by `(1 - u) * age / (1 + u)` where `u` is segment utilization. Separating **hot** (frequently overwritten) and **cold** (stable) data into distinct segments lets cold segments stay tightly packed while hot segments empty cheaply before cleaning.

### 3. Fast Crash Recovery

- Instead of scanning the entire disk (`fsck`), Sprite LFS loads the latest consistent **checkpoint region** and performs **roll-forward** along the log tail from the checkpoint to recover recently written data and metadata in seconds.
- **Primary Source**: M. Rosenblum and J. K. Ousterhout, "The Design and Implementation of a Log-Structured File System," *Proceedings of the 13th ACM SOSP* (1991) and *ACM Transactions on Computer Systems* 10(1), pp. 26-52 (Feb. 1992): https://web.stanford.edu/~ouster/cgi-bin/papers/lfs.pdf
