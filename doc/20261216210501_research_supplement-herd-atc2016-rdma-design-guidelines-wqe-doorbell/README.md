# Design Guidelines for High Performance RDMA Systems (USENIX ATC 2016 / HERD RPCs)

- **Track / Cells**: Track A (`A355`-`A357`)
- **Batch**: `21513-b268`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

In _Design Guidelines for High Performance RDMA Systems_ (USENIX ATC 2016 and USENIX `;login:` Fall 2016), Anuj Kalia, Michael Kaminsky, and David G. Andersen analyze low-level PCIe, CPU, and NIC microarchitectural bottlenecks on commodity RDMA NICs (InfiniBand, RoCE, and iWARP). Rather than treating RDMA verbs as abstract network primitives, the paper quantifies PCIe DMA reads (`PCIeRdCur`), DMA writes (`PCIeItoM`), CPU-initiated MMIO writes, and NIC processing-unit (PU) parallelism to derive concrete engineering rules, demonstrated on the **HERD** key-value store and a networked sequencer (`SpecS0` / `XSeq`).

## Core Microarchitectural Design Guidelines

### 1. Reduce CPU-Initiated MMIOs

When posting small messages (inlined `WRITE` and `SEND` Work Queue Elements, or WQEs), the default **WQE-by-MMIO** (BlueFlame) path optimizes latency by writing the WQE directly from the CPU to the NIC over PCIe MMIO, but consumes significant CPU cycles and PCIe transactions at high message rates. Two optimizations cut MMIO overhead sharply:

- **Doorbell Batching**: Posting multiple WQEs to a Queue Pair (QP) with a single Doorbell MMIO amortizes PCIe MMIO cost across the batch.
- **WQE Shrinking**: Because PCIe transactions align to 64-byte cache lines, trimming a WQE across a cache-line boundary (for example, from 129 bytes to 128 bytes) immediately drops CPU-generated MMIOs and PCIe transactions from 3 to 2. Techniques include compacting application payloads and overloading unused WQE header fields with application data.

### 2. Reduce NIC-Initiated DMAs

Every NIC-initiated DMA read or write consumes NIC processing power and PCIe bandwidth. Minimizing unnecessary completion-queue DMAs (via selective signaling), inlining small payloads, and maintaining high hit rates in NIC-internal caches (such as virtual-to-physical address translation tables for registered memory regions) avoids expensive PCIe cache-miss reads.

### 3. Engage Multiple NIC Processing Units (PUs)

Commodity RDMA NICs contain multiple internal Processing Units, and QPs map onto PUs. A common RDMA convention is to minimize the number of QPs (for example, one Unreliable Datagram QP per CPU core), which inadvertently pins each core to a single NIC PU and caps core throughput at single-PU speed. Alternating batched sends across multiple UD QPs per worker engages multiple NIC PUs in parallel while avoiding cross-PU synchronization contention.

## HERD RPC Protocol and Trade-Offs

The HERD RPC protocol combines asymmetric RDMA transports for low server overhead and high client scalability:

1. **Client Request**: Clients issue **unreliable one-sided `RDMA_WRITE`** operations directly into a per-client request memory region on the server.
2. **Server Processing**: A server worker thread polls the request memory region in memory (avoiding NIC completion-queue overhead on receive), executes the key-value or sequencer operation locally, and collects up to `N <= C` requests across clients.
3. **Server Response**: The worker replies using **Unreliable Datagram (`UD`) `SEND`** posted via a batched Doorbell across multiple UD QPs.

## Empirical Throughput and CPU Trade-Offs

- **HERD Key-Value Store**: Achieves **12.3 million ops/sec** on a single core and **98.3 million ops/sec** peak throughput (at which point PCIe bandwidth becomes the bottleneck), completing each operation in a single network round trip.
- **CPU vs. One-Sided READ Trade-Off**: Compared to a purely one-sided `RDMA_READ`-based key-value store (which requires two round-trip `RDMA_READ`s per GET while bypassing the server CPU), HERD achieves higher peak throughput and single-RTT latency but consumes substantial server CPU -- requiring at least seven server CPU cores to outperform the `RDMA_READ`-based design.

## Primary Sources

- [Design Guidelines for High Performance RDMA Systems (USENIX ATC 2016 PDF)](https://files.usenix.org/s3fs-public/cdn/atc16_paper-kalia.pdf)
- [Design Guidelines for High Performance RDMA Systems (USENIX ;login: Fall 2016 PDF)](https://www.usenix.org/system/files/login/articles/login_fall16_07_kalia.pdf)
  In _Design Guidelines for High Performance RDMA Systems_ (USENIX ATC 2016 and USENIX `;login:` Fall 2016), Anuj Kalia, Michael Kaminsky, and David G. Andersen analyze low-level PCIe, CPU, and NIC microarchitectural bottlenecks on commodity RDMA NICs (InfiniBand, RoCE, and iWARP). Rather than treating RDMA verbs as abstract network primitives, the paper quantifies PCIe DMA reads (`PCIeRdCur`), DMA writes (`PCIeItoM`), CPU-initiated MMIO writes, and NIC processing-unit (PU) parallelism to derive concrete engineering rules, demonstrated on the **HERD** key-value store and a networked sequencer (`SpecS0` / `XSeq`).
