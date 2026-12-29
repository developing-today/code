# Microsoft Flat Datacenter Storage (FDS, OSDI '12): Locality-Oblivious Blobs and the Tract Locator Table

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track A (`A403`-`A405`)
- **Primary Sources**:
  - Edmund B. Nightingale et al., _Flat Datacenter Storage_, 10th USENIX Symposium on Operating Systems Design and Implementation (OSDI '12): https://www.usenix.org/system/files/conference/osdi12/osdi12-final-75.pdf
  - Jeremy Elson et al., _Flat Datacenter Storage_, USENIX `;login:`: https://www.usenix.org/system/files/login/articles/02elson_005-015_online.pdf

## 1. Core Thesis: Locality-Oblivious Storage over Full-Bisection Networks

Traditional MapReduce/GFS architectures co-locate compute with local disks because cross-rack network bandwidth was scarce. **Flat Datacenter Storage (FDS)** starts from the opposite premise: when a Clos network delivers full bisection bandwidth and each storage node's network bandwidth matches its aggregate disk bandwidth, **storage can be completely disaggregated and locality-oblivious**, exposing the entire cluster's disk bandwidth uniformly to every compute node (demonstrated by setting the 2012 Daytona MinuteSort world record).

## 2. Data Model: GUID Blobs & 8 MB Tracts

- **Blobs**: Byte sequences named by a 128-bit GUID, extending dynamically from length 0 via `ExtendBlob` (which serializes concurrent appenders by handing out disjoint tract ranges for atomic append).
- **Tracts**: Sequentially numbered, mutable allocation units of **8 MB** (`2^23` bytes). An 8 MB tract amortizes HDD seek latency so random and sequential tract access achieve nearly identical throughput while keeping striping granular enough to spread work across all disks.
- **Per-blob metadata ("tract -1")**: Blob length and per-blob metadata live in a special tract (`tract -1`) located through the same mapping function as data tracts. Deleting a blob removes its metadata tract, and a background scrubber garbage-collects orphaned data tracts.

## 3. Tract Locator Table (TLT) & Stateless Metadata Server

Rather than storing per-file or per-chunk block maps on a central master (as in GFS/HDFS), FDS keeps only hardware-configuration state in the **Tract Locator Table (TLT)**:

- **Deterministic placement**: A client locates tract `i` of blob `g` by computing:
  `Tract Locator = (Hash(g) + i) mod TLT_Length` (using SHA-1 for `Hash(g)`).
- **Zero metadata traffic on the steady-state data path**: Because the TLT lists disks/tractservers rather than blobs, reads and writes never mutate it. Clients fetch the TLT once at startup and cache it long-term; it updates only when disks join or fail.
- **Stateless metadata server recovery**: The metadata server persists no durable state on disk. If it crashes, a new metadata server reconstructs the TLT by collecting current row/column assignments and version numbers from the tractservers.
- **Convoy avoidance**: TLT rows contain independent random permutations of tractservers, preventing multiple sequential readers from synchronizing into disk convoys.

## 4. Replication & Failure Recovery

- Each TLT row has as many columns as the replication factor (e.g., 3 columns for triple replication) plus a monotonic row version number.
- Tractservers send heartbeats to the metadata server. On timeout, the metadata server declares the tractserver dead, picks replacement disks for affected TLT rows, increments row versions, and coordinates parallel peer-to-peer recovery from surviving replicas across the full-bisection fabric. If a partitioned tractserver later reconnects, the metadata server orders its termination to prevent stale writes.

## 5. Verification Checklist for Disaggregated Storage Specs

- Confirm network-to-disk bandwidth provisioning per storage node avoids NIC bottlenecks during simultaneous client reads and replica rebuilds.
- Verify deterministic placement tables separate hardware membership changes from per-object mutations so metadata masters never sit on the read/write critical path.
- Ensure versioned fencing rejects stale writes from returning partitioned storage nodes.
  - Edmund B. Nightingale et al., _Flat Datacenter Storage_, 10th USENIX Symposium on Operating Systems Design and Implementation (OSDI '12): https://www.usenix.org/system/files/conference/osdi12/osdi12-final-75.pdf
  - Jeremy Elson et al., _Flat Datacenter Storage_, USENIX `;login:`: https://www.usenix.org/system/files/login/articles/02elson_005-015_online.pdf
