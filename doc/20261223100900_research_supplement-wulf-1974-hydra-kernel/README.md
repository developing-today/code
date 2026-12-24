# Wulf et al. (1974): HYDRA -- The Kernel of a Multiprocessor Operating System

- Story: `developing-today/code#21513` (Track A, cells `A784-A786`; parent `#18437`, epic `#20785`)
- Primary Source: W. Wulf, E. Cohen, W. Corwin, A. Jones, R. Levin, C. Pierson, and F. Pollack, "HYDRA: The Kernel of a Multiprocessor Operating System," _Communications of the ACM_, Vol. 17, No. 6, June 1974, pp. 337-345 (`https://dl.acm.org/doi/10.1145/355616.364017`)

## 1. Architectural Thesis: Separation of Mechanism and Policy

Built at Carnegie Mellon University for the C.mmp multiprocessor (up to 16 PDP-11 minicomputers sharing primary memory through a crossbar switch), HYDRA popularized one of operating systems' most durable design principles: **strict separation of mechanism from policy**.

Instead of embedding a single scheduler, pager, file system, or security policy inside the kernel, HYDRA's kernel implements only minimal, uniform, capability-enforced **mechanisms** for creating objects, naming them, and transferring control between protection domains. All **policies** (CPU scheduling heuristics, memory replacement, file hierarchies, accounting) execute in unprivileged user-space subsystems that can coexist or be swapped independently.

## 2. Core Primitives

1. **Typed Objects**: Every resource in HYDRA (memory pages, semaphores, procedures, processes, user-defined abstractions) is represented as an object carrying:
   - a globally unique 64-bit name,
   - a **type** (itself an object created by a subsystem),
   - a **data part** (raw bytes), and
   - a **C-list** (capability list pointing to other objects).
2. **Capabilities**: Unforgeable `(object_id, rights_mask)` references. Rights are split into **generic rights** enforced by the kernel (e.g., `GetData`, `PutData`, `GetCapa`, `PutCapa`, `Modify`, `Delete`) and **auxiliary (type-specific) rights** interpreted by the defining subsystem.
3. **Local Name Spaces (LNS)**: Each active procedure invocation runs inside its own LNS -- an object whose C-list defines the exact set of capabilities reachable by that invocation. HYDRA thereby implements **per-procedure protection domains** (solving the granularity limits of coarse ring hierarchies).

## 3. Capability Amplification

A central challenge of capability systems is letting a subsystem inspect the private representation of an object it owns _without_ granting that same raw access to its callers. HYDRA solved this with **rights amplification** via **Procedure Templates**:

- When a caller invokes a subsystem procedure `P` passing a capability to a typed object `X` with only an auxiliary right (e.g., `Append`), the kernel constructs a new LNS for `P`.
- If `P`'s parameter template holds a kernel-verified **amplification template** matching `X`'s type, the kernel temporarily _amplifies_ `X`'s capability inside `P`'s LNS (e.g., adding `PutData` / `Modify`) for the duration of the call.
- When `P` returns, the amplified capability disappears with `P`'s LNS; the caller never observes raw internal fields.

## 4. Historical Trade-Offs and Lessons

- **Strengths**: Clean extensibility for user-defined types, strong least-privilege isolation per call, and multiple concurrent scheduling/paging policies on one machine.
- **Costs**: Fine-grained capability checks and LNS allocation on every cross-domain call incurred substantial overhead on 1970s PDP-11 hardware, foreshadowing later microkernel IPC optimization work (L4, seL4).

## 5. Relevance to `developing-today/code`

HYDRA's mechanism-vs-policy split and rights amplification map cleanly onto `id` / `fleet` / `atlas` architecture: keep core runtime/auth primitives minimal and type-safe, delegate policy decisions (routing, quotas, retention) to pluggable higher-level services, and scope elevated service credentials strictly to the call boundary that owns the underlying state.
