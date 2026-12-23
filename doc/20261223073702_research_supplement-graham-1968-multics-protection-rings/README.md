# Robert M. Graham (1968): Protection in an Information Processing Utility (Multics Protection Rings)

- **Batch**: `21513-b586` (`Track A`, cells `A778-A780`)
- **Primary References**:
  - R. M. Graham, _Protection in an Information Processing Utility_, Communications of the ACM, Vol. 11, No. 5, May 1968, pp. 365-369 (originally presented at SOSP '67)
  - Direct hardware-successor paper documenting Graham's scheme and its Honeywell 6000 hardware realization: M. D. Schroeder and J. H. Saltzer, _A Hardware Architecture for Implementing Protection Rings_, CACM 1972 (`https://multicians.org/protection.html`, `https://web.mit.edu/saltzer/www/publications/HardArch.pdf`)

## Scope and Architectural Problem

Traditional dual-mode operating systems (binary user mode vs. supervisor mode) force every privileged subsystem -- file systems, compilers, accounting, and user-defined protected subsystems -- either into the monolithic all-powerful kernel or into unprivileged user space where callers can tamper with shared data. Graham (1968) generalized binary privilege into **concentric protection rings** within a segmented virtual memory (Multics), enabling mutually suspicious user subsystems and layered supervisor components to share a single process address space safely.

## Concentric Ring Hierarchy and Monotonic Privilege

In the Multics ring model:

- Each process has a fixed set of protection domains numbered `0` through `r - 1` (with `0` most privileged and higher numbers progressively less privileged).
- **Subset Invariant**: For any two rings `m > n`, the access capabilities available to a procedure executing in ring `m` are a subset of those available in ring `n`. Consequently, protection for a segment in ring `n` holds against all procedures executing in higher-numbered (less privileged) rings.

## Access Brackets, Call Brackets, and Gates

Every segment's access control metadata specifies a **ring bracket** `(R1, R2, R3)` (with `R1 <= R2 <= R3`) encoded in its Segment Descriptor Word (`SDW`) alongside read/write/execute flags:

| Bracket / Extension           | Ring Range     | Permitted Operation                                                                                                                                                       |
| ----------------------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Write bracket                 | `0 .. R1`      | Procedures executing in rings `<= R1` may write to the segment (if write bit is set).                                                                                     |
| Read bracket                  | `0 .. R2`      | Procedures executing in rings `<= R2` may read the segment (if read bit is set).                                                                                          |
| Execute bracket               | `R1 .. R2`     | Procedures executing in `R1 .. R2` may execute the segment without changing rings.                                                                                        |
| Call bracket (gate extension) | `R2 + 1 .. R3` | Less-privileged callers in `R2 < i <= R3` may invoke the segment ONLY through designated **gates** (protected entry points), transitioning execution inward to ring `R2`. |

Calls from ring `i > R3` are prohibited. This structure allows a user-written subsystem (for example, a grading program or proprietary database library) to run in an intermediate ring between the OS kernel and untrusted callers, exposing controlled entry points without kernel modification.

## From Software Gatekeeper (GE-645) to Hardware Rings (Honeywell 6000)

On the initial GE-645 Multics processor (documented in Graham 1968), hardware provided segmented addressing and basic access checks, so cross-ring calls trapped into a software **gatekeeper** that validated arguments, switched stacks, and updated descriptors. Schroeder and Saltzer (1972) subsequently moved Graham's ring brackets (`SDW.R1`, `SDW.R2`, `SDW.R3`), effective ring validation (`TPR.RING = max(IPR.RING, PRn.RING)` to prevent confused-deputy pointer forgery), and `CALL`/`RETURN` gate transitions directly into Honeywell 6000 processor hardware, eliminating software trap overhead for cross-ring calls.
