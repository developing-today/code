# Research Supplement: Accetta et al. (1986) -- Mach: A New Kernel Foundation for UNIX Development

- **Batch**: `21513-b403` (Track A, cells `A535-A537`)
- **Primary Source**: M. Accetta, R. Baron, W. Bolosky, D. Golub, R. Rashid, A. Tevanian, and M. Young, "Mach: A New Kernel Foundation for UNIX Development," Proceedings of the Summer 1986 USENIX Conference, pp. 93-112, July 1986: <https://cseweb.ucsd.edu/classes/wi11/cse221/papers/accetta86.pdf>

## 1. Core Kernel Abstractions

Designed at Carnegie Mellon University for both tightly coupled multiprocessors and loosely coupled networks while preserving 4.3BSD UNIX compatibility, Mach decomposes the traditional UNIX process into orthogonal primitives:

- **Task**: The unit of resource allocation, encapsulating a paged virtual address space and protected port capabilities. A classic UNIX process is represented as a task containing a single thread.
- **Thread**: The lightweight unit of CPU execution state operating within a task; multiple threads in one task execute concurrently across multiprocessor cores.
- **Port & Messages**: A port is a kernel-protected, finite-length message queue with many possible senders and a single receiver. Access to kernel services and objects is governed by holding send or receive port capabilities.

## 2. Virtual Memory and Copy-on-Write Integration

- **Address Maps & Virtual Copy**: Each task maintains a doubly linked address map describing virtual memory regions. Virtual memory is tightly integrated with IPC so large messages transfer across address spaces via copy-on-write virtual copies without physically copying bytes unless modified.
- **Default & External Paging**: Unbacked memory is zero-filled on demand, and the default pager backs page-outs onto standard file systems rather than requiring dedicated paging partitions -- paving the way for user-space external memory objects.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the USENIX 1986 paper URL resolves.
