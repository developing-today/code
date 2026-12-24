# Research Supplement: McKusick, Joy, Leffler & Fabry (1984) -- A Fast File System for UNIX

- **Batch / Cell**: `21513-b419` / Track A (`A556-A558`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [M. K. McKusick, W. N. Joy, S. J. Leffler, and R. S. Fabry, "A Fast File System for UNIX", ACM Transactions on Computer Systems, Vol. 2, No. 3, August 1984](https://web.eecs.umich.edu/~prabal/teaching/eecs582-w13/readings/mckusick84ffs.pdf)
  - [Semantic Scholar Record: A fast file system for UNIX (1984)](https://www.semanticscholar.org/paper/A-fast-file-system-for-UNIX-McKusick-Joy/12a0046a1197ae63c3d616c74e367dc583cef196)

## 1. Historical Bottleneck in the Original UNIX File System

The original UNIX file system used 512-byte disk blocks placed arbitrarily across the data region with a simple linked-list free list and separated inodes from data blocks. On VAX-11 hardware, fragmentation and long seeks between inodes, indirect blocks, and data blocks severely capped throughput relative to raw disk bandwidth.

## 2. Structural Architecture of the 4.2BSD Fast File System (FFS)

FFS reorganized on-disk layout around hardware geometry and access locality:

- **Larger Blocks and Fragments**: Increased minimum block size to 4096 bytes (or larger) so single disk transfers move substantially more data, while subdividing blocks into smaller fragments so small files do not waste space.
- **Cylinder Groups**: Partitioned the disk into cylinder groups, each holding its own redundant superblock copy, bitmaps of free blocks/fragments, and local inodes (by default one inode per 2048 bytes of cylinder group space).
- **Locality and Spreading Policies**:
  - **Inode locality**: Places inodes of files in the same directory into the same cylinder group so directory traversal avoids cross-disk seeks.
  - **Data block locality**: Places sequential data blocks of a file in the same cylinder group at rotationally optimal positions; when a file exceeds 48 KB (and at every subsequent megabyte), FFS switches to a cylinder group with above-average free blocks to prevent one large file from exhausting locality for other files.
- **Hardware Parameterization**: Parameterizes rotational layout delay and optimal I/O block size (exposed to applications) so allocation adapts to disk and host characteristics.

## 3. Functional Enhancements

Alongside up to 10x throughput improvements over the traditional 512-byte UNIX file system, 4.2BSD FFS introduced long variable-length file names, advisory file locking, symbolic links spanning file systems, atomic `rename`, and administrative disk quotas.

## 4. Relevance to `developing-today/code`

FFS's core design trade-off -- balancing spatial locality for related records against spreading large allocations so hot regions do not saturate -- remains foundational for storage engines, arena allocators, and on-disk index layouts in `developing-today/code`.

## 5. Verification Checklist for Integrator

- Verify all source URLs resolve and match McKusick et al. (1984).
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
