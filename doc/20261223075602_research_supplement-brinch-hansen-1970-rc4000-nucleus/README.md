# Brinch Hansen (1970): The Nucleus of a Multiprogramming System (RC 4000)

## Scope and Context

- **Batch / Track**: `21513-b574` / Track A (`A763-A765`)
- **Primary Paper**: [Per Brinch Hansen, "The Nucleus of a Multiprogramming System", Communications of the ACM, 13(4):238-241+ (April 1970)](https://read.seas.harvard.edu/cs161/2024/pdf/hansen70nucleus.pdf)

## Architectural Goal

Rather than hard-coding a single scheduling or resource-management policy into the kernel, the RC 4000 **system nucleus** implements only three foundational mechanisms: simulation of parallel processes, inter-process communication, and dynamic creation, control, and removal of processes. Higher-level operating systems run as ordinary programs above the nucleus, can be written in high-level languages (ALGOL/FORTRAN on the RC 4000), and can be replaced dynamically or executed simultaneously without modifying the nucleus.

## Message-Buffer IPC Primitives

The nucleus manages a common pool of message buffers and a message queue per process, exposing four communication primitives:

1. **`send message`**: Copies a message into the first available buffer from the pool, enqueues it on the named receiver's queue (waking the receiver if waiting), and returns the buffer identity to the sender so the sender can continue immediately.
2. **`wait message`**: Delays the caller until a message arrives in its queue, then removes the buffer from the queue and delivers sender name, contents, and buffer identity.
3. **`send answer`**: Copies an answer into the received message's buffer, delivers it back to the original sender's queue (waking the sender if waiting), and lets the responder continue immediately.
4. **`wait answer`**: Delays the original sender until an answer arrives in a specific buffer, copies the answer into the process, and returns the buffer to the common pool.

To prevent a buggy or malicious process from exhausting the finite shared buffer pool, the nucleus enforces a per-process limit on simultaneously outstanding messages.

## Internal vs. External Processes and Process Hierarchy

- **Uniform I/O Abstraction**: **Internal processes** execute programs, while **external processes** represent peripheral I/O devices; both communicate through the same message/answer protocol, with the nucleus translating I/O completion interrupts into answers.
- **Family-Tree Control**: All resources are initially owned by the basic operating system `S`. The parent-child process hierarchy governs solely **process control** (create, start, stop, remove) and **resource allocation**; CPU time is shared round-robin across active processes regardless of tree depth, and any process may communicate with any other.
