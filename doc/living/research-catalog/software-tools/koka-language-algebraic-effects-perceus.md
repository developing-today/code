# Koka Language — Algebraic Effect Handlers, Perceus Reuse & C Backend

- **Slug**: `koka-language-algebraic-effects-perceus`
- **Category**: `software-tools`
- **Lane**: `lane-3` (`languages-apps-runtimes`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Perceus Reference Counting, FBIP & Roc's Memory Model](../topics-concepts/perceus-reference-counting-fbip-roc-memory.md)
  - [Roc Programming Language & Platform Architecture](./roc.md)

## Overview

**Koka** (developed by Daan Leijen and collaborators at Microsoft Research) is a strongly typed functional language with row-polymorphic **algebraic effect handlers** and the reference implementation of **Perceus reference counting** and **FP² (`fip`/`fbip`)** in-place reuse analysis, compiling directly to portable C ([FP² Paper](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fbip.pdf)).

## Initial Takeaways & Open Questions

- **Design Lab for Roc**: Koka's `fip(n)` static verification and evidence-passing compilation for algebraic effects directly inform functional systems-language design alongside Roc's platform/host architecture.
- **Next Deep-Research Questions**:
  1. Compare Koka's algebraic effect handlers against Roc's platform-managed effects (`Task` / host abilities) for deterministic simulation and testing.
  2. Benchmark Koka's C backend + Perceus reuse against Roc and Rust on tree/graph transformations.
