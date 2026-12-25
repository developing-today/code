# Research Supplement: WAFL -- File System Design for an NFS File Server Appliance (USENIX Winter 1994)

- Track / Cells: Track A (A454-A456)
- Batch: 21513-b342 (`code-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [Dave Hitz, James Lau, Michael Malcolm -- File System Design for an NFS File Server Appliance (USENIX Winter 1994)](https://www.usenix.org/conference/usenix-winter-1994-technical-conference/file-system-design-nfs-file-server-appliance)
- Reference PDF: [NetApp Technical Report (Princeton COS 318 archive)](https://www.cs.princeton.edu/courses/archive/fall14/cos318/reading/netapp.pdf)

## Design Goals

WAFL (Write Anywhere File Layout) was designed for dedicated Network Appliance NFS file server appliances around four core requirements:

1. Fast NFS service under write-heavy network workloads.
2. Large file systems (tens of GB) capable of growing dynamically as disks are added.
3. High performance over RAID (notably RAID-4), coalescing multiple writes into full RAID stripes.
4. Fast restart after unclean shutdowns (power loss or crash) without running `fsck`.

## On-Disk Tree and Metadata-as-Files Architecture

- **Fixed block size**: 4 KB blocks with no fragments; each WAFL inode holds 16 block pointers all referencing the same tree level (direct data blocks for files under 64 KB; indirect blocks above 64 KB).
- **Metadata stored in files**: The inode file, block-map file, and inode-map file are themselves ordinary WAFL files, allowing metadata blocks to be written anywhere on disk just like user data.
- **Root inode exception**: The sole fixed-location block on disk is the root inode describing the inode file, which bootstraps the entire tree.
- **Block-map bitmask**: Each 4 KB block has a 32-bit entry in the block-map file (bit 0 for the active file system; subsequent bits for individual Snapshots).

## Copy-on-Write Snapshots and Consistency Points

- **Snapshots**: Creating a Snapshot duplicates only the root inode. Modified blocks are written to new locations (propagating copy-on-write updates up to the root) while Snapshot blocks remain untouched. Users access read-only Snapshots via a hidden `.snapshot` directory in every directory. Deleting a Snapshot zeros its root inode and clears its bit across the block-map file.
- **Consistency points and NVRAM**: Every few seconds (e.g., 10 seconds) or when half of NVRAM fills, WAFL flushes an internal unnamed Snapshot called a **consistency point**. Incoming NFS requests are logged into one of two alternating NVRAM logs, removing disk allocation from the synchronous NFS reply path and allowing WAFL to allocate and write batched updates in a single write episode.
- **Crash recovery**: Because WAFL writes all data and metadata blocks for a consistency point before updating the root inode, the on-disk image is always consistent at the last consistency point; after a crash, WAFL simply replays logged NFS operations from NVRAM.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `67f57470c4d896d4135a1c4694d2119c6b4fb811`.
