# Research Supplement: Amoeba -- A Distributed Operating System for the 1990s

- **Batch**: `21513-b392` (Track A, cells `A520-A522`)
- **Primary Sources**:
  - S. J. Mullender, G. van Rossum, A. S. Tanenbaum, R. van Renesse, and H. van Staveren, "Amoeba: A Distributed Operating System for the 1990s," _IEEE Computer_, vol. 23, no. 5, pp. 44-53, May 1990 (<https://www.computer.org/csdl/magazine/co/1990/05/r5044/13rRUyYjK7e>)
  - Author PDF mirror (Cornell CS): <https://www.cs.cornell.edu/home/rvr/papers/Amoeba1990s.pdf>

## 1. Architecture and Processor Pool Model

Developed at Vrije Universiteit (VU) and CWI in Amsterdam, Amoeba 4.0 presents a distributed cluster as a single transparent timesharing system across four hardware roles: workstations (interactive UI), a shared processor pool (single-board compute nodes allocated on demand for parallel builds and jobs), specialized servers (file, directory, process), and gateways.

## 2. Capabilities, Objects, and Microkernel RPC

- **Capability Structure**: Every object is managed by a user-space server and named by a sparse capability containing four fields: a randomly chosen 48-bit **service port**, an **object number**, a **rights** bitmask, and a cryptographic **check** field preventing user tampering without requiring kernel-maintained access tables.
- **RPC Primitives**: Client and server threads communicate via three minimal kernel primitives -- `DoOperation` (client request/wait), `GetRequest` (server listen on port), and `PutReply` (server reply) -- with stubs generated from the Amoeba Interface Language (AIL).
- **Process Stunning for Debugging and Migration**: Processes exist in `running` or `stunned` states; both remote debugging and live process migration work by stunning a process, transferring its descriptor/memory via a handler, and resuming or terminating it.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the IEEE Computer and Cornell PDF URLs resolve.
  - S. J. Mullender, G. van Rossum, A. S. Tanenbaum, R. van Renesse, and H. van Staveren, "Amoeba: A Distributed Operating System for the 1990s," *IEEE Computer*, vol. 23, no. 5, pp. 44-53, May 1990 (<https://www.computer.org/csdl/magazine/co/1990/05/r5044/13rRUyYjK7e>)
