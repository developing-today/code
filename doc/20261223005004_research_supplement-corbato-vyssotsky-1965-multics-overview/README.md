# Research Supplement: Corbato & Vyssotsky (1965) -- Introduction and Overview of the Multics System

- **Batch**: `21513-b560` (Track A, items `A745-A747`)
- **Primary References**:
  - [DBLP Record: Fernando J. Corbato & Victor A. Vyssotsky, AFIPS FJCC 1965, pp. 185-196](https://dblp.org/pid/c/FernandoJCorbato)
  - [Multics -- The First Seven Years (Bibliographic Reference)](https://multicians.org/f7y.html)
  - [A Managerial View of the Multics System Development](https://multicians.org/managerial.html)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Historical Context and the Computer Utility Vision

Presented at the 1965 AFIPS Fall Joint Computer Conference (Proceedings Vol. 27, pp. 185--196), Fernando J. Corbato and Victor A. Vyssotsky's "Introduction and Overview of the Multics System" introduced the architectural blueprint for Multics (Multiplexed Information and Computing Service), a joint project of MIT Project MAC, Bell Telephone Laboratories, and General Electric. Motivated by programmer frustration with batch-processing turnaround, Multics framed computing as a continuously available public utility supporting remote interactive terminals, controlled information sharing, and long-term architectural evolution.

## 2. Foundational Operating System Innovations

The Multics architecture established several core abstractions that shaped modern operating systems:

1. **Single-Level Store**: Multics eliminated the sharp division between primary memory and secondary storage files by representing files as named segments mapped directly into a process's virtual address space.
2. **Hierarchical File System**: Multics pioneered a tree-structured directory hierarchy with long symbolic names, multiple names per entry, and symbolic links.
3. **Hardware-Backed Protection Rings**: Rather than a binary user/kernel split, Multics introduced concentric protection rings with per-process, per-ring stacks to isolate supervisor layers and user subsystems.
4. **User-Space Command Processor and High-Level Implementation**: The command shell ran as ordinary user code (directly inspiring the Unix shell), and the operating system itself was written predominantly in a high-level language (PL/I) to improve maintainability and portability across hardware revisions.

## 3. Design for Evolution

A defining theme of Corbato and Vyssotsky's overview -- reinforced in later retrospective analyses of Multics development -- is designing systems explicitly to evolve as hardware capabilities and user workloads change. Clear written specifications, modular supervisor boundaries, and high-level language implementation allowed the system to survive multi-year team transitions and hardware platform upgrades without full rewrites.

## 4. Relevance to developing-today/code

For long-lived platform services (`id`, `fleet`, `super`, `atlas`, `launchpad`) in `developing-today/code`:

1. Unifying storage and access abstractions cleanly (the modern descendant of Multics's single-level store and hierarchical namespaces) reduces impedance mismatch across tools.
2. Designing explicit privilege boundaries and user-space extensible interfaces from day one enables continuous evolution without breaking core invariants.
