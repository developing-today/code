# Research Supplement: Thompson (1984) -- Reflections on Trusting Trust

- **Batch**: `21513-b434` (`code-producer-seat`)
- **Track / Cells**: Track A (`A577-A579`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Ken Thompson, "Reflections on Trusting Trust," _Communications of the ACM_ (ACM Turing Award Lecture), Vol. 27, No. 8, August 1984, pp. 761-763, DOI `10.1145/358198.358210` (https://dl.acm.org/doi/10.1145/358198.358210)
  - Public archival PDF: https://www.cs.cmu.edu/~rdriley/487/papers/Thompson_1984_ReflectionsonTrustingTrust.pdf

## 1. Core Thesis

In his 1983 ACM Turing Award Lecture (published August 1984), Ken Thompson demonstrates that source-code inspection alone cannot guarantee a program is free of Trojan horses: a self-hosting compiler binary can perpetuate a hidden backdoor across clean recompilations without leaving any trace in the compiler's own source code.

## 2. The Three-Stage Construction

Thompson builds the attack incrementally across three stages:

1. **Stage I -- Self-Reproducing Program (Quine)**: A C program that outputs an exact copy of its own source code. Thompson highlights two key properties: (a) such a program can be generated mechanically by another program, and (b) it can carry arbitrary extra payload ("excess baggage") that is reproduced alongside the core quine.
2. **Stage II -- Self-Hosting Compiler Teaching**: A C compiler written in C can be taught a new feature (e.g., recognizing the `\v` vertical-tab escape sequence by emitting ASCII `11`). Once the modified compiler compiles itself into a new binary, the hardcoded numeric constant `11` can be removed from the source and replaced with `'\v'`; the knowledge now lives solely in the binary chain.
3. **Stage III -- Self-Perpetuating Compiler Trojan**: Applying Stage I and Stage II together, a compiler is modified to recognize two patterns:
   - Compiling the UNIX `login` command -> inject a backdoor accepting a master password.
   - Compiling the C compiler itself -> inject both the `login` Trojan and the self-reproducing compiler-Trojan logic.
     After installing the compiled binary and deleting the malicious code from the compiler source, rebuilding the compiler from completely clean source still produces a compromised binary.

## 3. Lasting Systems Security Implications

- **Trust Boundary**: "You can't trust code that you did not totally create yourself" -- trust extends transitively down through compilers, assemblers, linkers, loaders, operating systems, and hardware microcode.
- **Modern Mitigations**: Thompson's lecture directly motivated **reproducible builds**, **Diverse Double-Compiling (DDC)** (David A. Wheeler), and **bootstrappable builds** (minimizing opaque binary seeds down to auditable hex/stage0 bootstraps).

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm DOI and archival PDF URLs resolve and verify bibliographic metadata (CACM Vol. 27, No. 8, August 1984, pp. 761-763).
