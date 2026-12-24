# Schroeder & Saltzer (1972): A Hardware Architecture for Implementing Protection Rings

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b565` (`code-producer-seat`)
- **Cells**: `A751`, `A752`, `A753`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

Michael D. Schroeder and Jerome H. Saltzer's landmark paper, _"A Hardware Architecture for Implementing Protection Rings"_ (published in _Communications of the ACM_, Vol. 15, No. 3, March 1972, pp. 157-170, and presented at the 3rd ACM Symposium on Operating Systems Principles), specifies the processor hardware mechanisms designed for the second-generation Multics hardware base to enforce concentric protection rings directly in segmented virtual memory hardware.

## Segmented Addressing & Protection Ring Model

- **Two-Part Segmented Addresses**: Programs in Multics reference memory not by flat physical addresses, but by independent segments identified by number: a two-part address `(s, w)` selects word `w` within segment `s`.
- **Concentric Privilege Domains**: Each process has `r` concentric protection rings numbered `0` through `r - 1` (ring `0` being the most privileged). Access capabilities available in ring `m` are strictly constrained to be a subset of those in ring `n` whenever `m > n`.
- **Uniform Procedure-Call Abstraction**: A central design goal is making a call from a user procedure into a protected subsystem (including the supervisor) structurally identical to a normal call to a companion user procedure, using the same argument-passing and argument-referencing conventions without trapping to software for standard inward calls and outward returns.

## Hardware Mechanisms

- **Segment Descriptor Word (SDW) Gates**: To validate cross-ring entry points without an expensive software table lookup, all valid entry points (gates) of a segment are gathered contiguously starting at offset `0`, allowing the hardware descriptor to store a single compact bound field (`SDW.GATE`) specifying the count of valid gate locations.
- **Pointer Registers & Effective Ring Number**: Pointer registers carry both a two-part address `(s, w)` and an associated ring number. During operand address formation (including indirection), the processor computes an effective ring number (combining the executing ring and pointer ring numbers) to validate every memory reference and prevent confused-deputy privilege escalation when a lower-ring callee dereferences arguments passed by a higher-ring caller.
- **Hardware `CALL` and `RETURN` Instructions**:
  - `CALL` automatically transitions execution to a lower-numbered (more privileged) ring when targeting a valid gate, recording the caller's ring securely so the callee cannot be tricked into returning to a lower ring than the caller.
  - `RETURN` automatically transitions execution back to a higher-numbered (less privileged) ring.
  - Upward calls (to a less privileged ring) and downward returns (to a more privileged ring) are uncommon and trigger hardware traps for software mediation.

## Historical Significance

Hardware protection rings introduced in Multics directly shaped modern CPU privilege-level architectures (such as x86 rings 0-3 and ARM exception levels), gate-descriptor call mechanisms, and capability/domain isolation models in contemporary operating systems.

## Primary Sources

- [MIT Archive: Schroeder & Saltzer (1972), A Hardware Architecture for Implementing Protection Rings (PDF)](https://web.mit.edu/saltzer/www/publications/HardArch.pdf)
- [Microsoft Research Publication Record: A Hardware Architecture for Implementing Protection Rings](https://www.microsoft.com/en-us/research/publication/a-hardware-architecture-for-implementing-protection-rings/)
