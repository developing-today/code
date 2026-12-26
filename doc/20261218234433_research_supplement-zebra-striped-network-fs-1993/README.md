# Research Supplement: The Zebra Striped Network File System (1993)

- **Batch**: `21513-b369` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A490`-`A492`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: J. H. Hartman and J. K. Ousterhout, _The Zebra Striped Network File System_, Proceedings of the 14th ACM SOSP, pp. 29-43 (December 1993) -- https://dblp.org/rec/conf/sosp/HartmanO93

## 1. Per-Client Log Striping Across Network Storage Servers (A490)

Zebra combines **Log-Structured File System (LFS)** write coalescing with **RAID-style network striping** to achieve high throughput for both large sequential files and small random writes across multiple storage servers:

- **Client-Side Log Formation**: Instead of striping each file independently across servers (which suffers from small-write parity read-modify-write penalties), each Zebra client bundles all of its own dirty data blocks across multiple files into a single sequential **client log** stream and stripes full-width **stripes** (data fragments + parity fragment) across the storage servers.
- **Eliminating Small-Write Parity Overhead**: Because every stripe is written in full by a single client, parity is computed entirely in client memory over the new stripe fragments with **zero read-modify-write** round-trips and no inter-client parity locking.

## 2. Separated Metadata Manager, Deltas, and Stripe Cleaner (A491)

- **Storage Servers vs. File Manager**:
  - **Storage Servers** are dumb, append-only fragment stores exposing simple fragment read/write/delete operations.
  - **File Manager** tracks file metadata (inodes, block pointers, directories) off the data path; clients transfer file data directly to/from storage servers and send compact **deltas** describing block-pointer updates to the File Manager.
- **Crash Recovery & Distributed Cleaning**: Because storage fragments and metadata deltas are logged, the File Manager replays client stripe logs on recovery to reconcile in-flight writes and verify parity consistency. A background **stripe cleaner** reclaims sparse stripes by reading live blocks, rewriting them into fresh full stripes, and issuing reject/delete deltas to update the File Manager atomically.

## 3. Spec-Gen Invariants and Test Targets (A492)

- **Striped Log & Parity Recovery Test Targets**:
  1. Verify a single storage server failure is transparently reconstructed by XORing the surviving data fragments and the parity fragment of any committed stripe.
  2. Verify concurrent writes from two independent clients produce disjoint client stripes with zero parity lock contention or torn parity updates.
  3. Verify a File Manager crash replays uncommitted client deltas idempotently so no acknowledged file write is lost and no partial stripe leaves dangling block pointers.
  4. Verify the stripe cleaner never deletes a fragment until all live blocks within that stripe have been durably rewritten and their metadata deltas committed.
- **Primary Source**: J. H. Hartman and J. K. Ousterhout, _The Zebra Striped Network File System_, Proceedings of the 14th ACM SOSP, pp. 29-43 (December 1993) -- https://dblp.org/rec/conf/sosp/HartmanO93
