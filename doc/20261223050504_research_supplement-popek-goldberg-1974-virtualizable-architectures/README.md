# Research Supplement: Popek & Goldberg (1974) -- Formal Requirements for Virtualizable Third Generation Architectures

- **Track / Cells**: Track A (`A757-A759`)
- **Batch**: `21513-b569` (`code-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - [Popek & Goldberg (1974), _Formal Requirements for Virtualizable Third Generation Architectures_ (Princeton reading copy)](https://www.princeton.edu/~rblee/ELE572Papers/Fall04Readings/secureOS/popek_virtualizable.pdf)
  - [The Morning Paper Summary: Formal Requirements for Virtualizable Third Generation Architectures](https://blog.acolyer.org/2016/02/19/formal-requirements-for-virtualizable-third-generation-architectures/)

## 1. Abstract Machine Model

Popek and Goldberg formalize a conventional third-generation computer (such as IBM 360, Honeywell 6000, or DEC PDP-10) as a finite state machine $S = (E, M, P, R)$:

- **$E$**: Linear, uniformly addressable executable storage of size $q$.
- **$M$**: Processor mode (`supervisor` or `user`).
- **$P$**: Program counter ($0 \le P < b$).
- **$R = (l, b)$**: Relocation-bounds register mapping relative addresses to physical storage via base $l$ and size bound $b$ (trapping on out-of-bounds memory access).

When an instruction traps, memory remains unchanged except that the pre-trap PSW is stored at a designated location (`E[0]`) and a new PSW is loaded from `E[1]`, transferring control to the trap handler.

## 2. Three Essential Properties of a Virtual Machine Monitor (VMM)

A virtual machine is an efficient, isolated duplicate of the real machine. A VMM (hypervisor) must satisfy three properties:

1. **Equivalence (Fidelity)**: Any program executing under the VMM exhibits behavior essentially identical to execution on the bare physical machine (barring resource availability and timing dependencies).
2. **Resource Control (Safety / Isolation)**: The VMM retains complete control of physical resources; a guest cannot access unallocated resources, and the VMM can reclaim allocated resources.
3. **Efficiency**: A statistically dominant subset of guest instructions executes directly on bare hardware without VMM trap-and-emulate intervention.

## 3. Instruction Classification and the Primary Theorem

Popek and Goldberg partition an ISA's instructions along two axes:

- **Privileged instructions**: Instructions that trap in `user` mode, do not trap in `supervisor` mode, and do not memory-trap (note: a silent no-op in user mode is _not_ privileged because it does not trap).
- **Sensitive instructions**:
  - _Control-sensitive_: Attempt to modify allocated memory resources ($R$) or processor mode ($M$) without memory-trapping.
  - _Behavior-sensitive_: Execution result depends on physical memory location (location-sensitive) or current processor mode (mode-sensitive).
- **Innocuous instructions**: Instructions that are neither control-sensitive nor behavior-sensitive.

**Primary Theorem (Trap-and-Emulate Virtualizability)**: For any conventional third-generation computer, a VMM may be constructed if the set of **sensitive instructions** is a subset of the set of **privileged instructions**.

**Recursive Virtualization**: A machine is recursively virtualizable if it is virtualizable and a VMM without timing dependencies can be constructed for it.

## 4. Enduring Systems Architecture Impact

- **x86 virtualization history**: Classic x86 violated the Popek-Goldberg theorem because ~17 sensitive instructions (such as `POPF`, `SGDT`, `SIDT`, `PUSH CS`) did not trap in ring 3, forcing early hypervisors to use binary translation (VMware) or paravirtualization (Xen) until hardware extensions (Intel VT-x / AMD-V) restored trap-and-emulate semantics.
- **ISA verification**: The subset criterion (`Sensitive <= Privileged`) remains the canonical litmus test for hardware virtualization extensions and microVM isolation boundaries.
