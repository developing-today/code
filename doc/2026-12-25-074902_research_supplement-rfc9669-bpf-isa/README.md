# Research Supplement: RFC 9669 - BPF Instruction Set Architecture (ISA)

- **Batch / Track**: 21513-b669 / Track I (I883-I885)
- **Primary Source**: IETF RFC 9669, _BPF Instruction Set Architecture (ISA)_, Proposed Standard, October 2024
- **Editor / Area**: D. Thaler (Ed.), BPF Working Group / Internet Area
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9669/ (DOI: 10.17487/RFC9669)
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9669 standardizes the eBPF (BPF) Instruction Set Architecture as an IETF Proposed Standard, defining the 64-bit basic and 128-bit wide instruction encodings, eleven registers (`R0`-`R10`), eight instruction classes, seven modular conformance groups, deterministic arithmetic and division/modulo edge-case semantics, atomic memory operations, and two IANA registries that govern immutable ISA evolution.

## 2. Core ISA Specification

### 2.1 Encoding, Registers & Instruction Classes

- **Instruction Widths**: Basic instructions are 64 bits wide (`opcode`, 4-bit `dst`, 4-bit `src`, 16-bit `offset`, 32-bit `imm`); wide instructions occupy 128 bits (two consecutive 64-bit slots) for 64-bit immediate loads and platform-resolved references (`map_by_fd`, `map_by_idx`, `var_addr`, `code_addr`).
- **Registers**: Ten general-purpose 64-bit registers (`R0`-`R9`) plus a read-only frame pointer (`R10`).
- **Eight Instruction Classes**: `LD`, `LDX`, `ST`, `STX`, `ALU` (32-bit), `JMP` (64-bit), `JMP32` (32-bit), and `ALU64` (64-bit).

### 2.2 Conformance Groups & Deterministic Semantics

- **Seven Conformance Groups**:
  - `base32` (mandatory baseline), `base64`, `atomic32`, `atomic64`, `divmul32`, `divmul64`, and deprecated `packet` (legacy socket-filter packet access).
- **Deterministic Overflow & Division/Modulo**:
  - Integer arithmetic wraps modulo 2^32 (`ALU`) or 2^64 (`ALU64`) with no hardware trap.
  - Division by zero yields `0` instead of faulting.
  - Modulo by zero leaves `dst` unchanged in `ALU64` and zeroes the upper 32 bits of `dst` in `ALU`.
  - Signed division and modulo use truncated division semantics.
- **Calls & Atomics**:
  - `CALL` supports static helper IDs, PC-relative local function offsets, and BTF IDs.
  - Atomic memory operations (`STX` with `ATOMIC` mode) cover `ADD`, `OR`, `AND`, `XOR` (each with optional `FETCH` modifier), plus `XCHG` and `CMPXCHG`.

### 2.3 Security & IANA Governance

- **Verification & JIT Preference**: RFC 9669 highlights that safe execution relies on static verifiers (such as the Linux kernel verifier or PREVAIL) to enforce memory safety and termination, and recommends JIT compilation over in-kernel interpreters to mitigate speculative execution side-channel gadgets.
- **IANA Registries**: Establishes the `BPF Instruction Conformance Groups` registry (enforcing immutable group definitions via `includes`/`excludes` composition so new instructions never silently mutate an existing group) and the `BPF Instruction Set` registry.

## 3. Architectural Applicability to developing-today/code

- **Immutable Capability Groups**: Modeling runtime feature profiles as immutable conformance groups with explicit `includes`/`excludes` prevents silent compatibility drift across toolchains and execution targets.
- **Total, Trap-Free Sandboxed Arithmetic**: Defining deterministic results for division/modulo by zero and overflow eliminates untrusted-code fault paths in portable sandboxes and plugin VMs.
- **Static Verification + JIT Policy**: Requiring static verification prior to execution and preferring JIT over generic bytecode interpreters aligns with defense-in-depth hardening.

## 4. Verification & Handoff Notes

- Strictly additive documentation supplement; no runtime code, Cargo manifests, or build files modified.
- `compiled_by_producer: false`; integrator should verify clean `git am --3way` application and markdown hygiene.
