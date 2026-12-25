# Research Supplement: Property Testing, Structure-Aware Fuzzing, and Bounded Model Checking (Track I: I22-I24)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track I (I22 Proptest and Hypothesis stateful shrinking, I23 cargo-fuzz and arbitrary structure-aware fuzzing, I24 Kani and TLA+ bounded model checking)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement compares automated verification techniques for ID's protocol parsers, sync state machines, and storage invariants:

1. How do Hypothesis and Proptest use integrated shrinking to produce minimal counterexamples for stateful command sequences?
2. How does structure-aware fuzzing (`cargo-fuzz` + `arbitrary`) reach deep protocol states that raw byte-mutation fuzzers rarely exercise?
3. Where do bounded model checkers (Kani for Rust code) and specification checkers (TLA+ for distributed protocols) complement randomized testing?

## 2. Primary Source Findings

### 2.1 Property-Based Testing and Integrated Shrinking (I22)

Both Hypothesis and Proptest improve on classic QuickCheck by coupling value generation and shrinking (see [Proptest Book](https://proptest-rs.github.io/proptest/intro.html) and [Hypothesis Documentation](https://hypothesis.readthedocs.io/en/latest/)).

- **Strategy-based shrinking**: Because shrinking operates on the generator tree (Proptest) or underlying choice sequence (Hypothesis) rather than solely on output types, shrunk counterexamples automatically preserve generator invariants (for example, valid graph indices or balanced ranges).
- **Stateful model testing**: Generators emit sequences of abstract operations (insert, delete, compact, reconnect) applied in lockstep to both the production implementation and a simple in-memory reference model, asserting equivalence after every step.
- **Regression persistence**: Discovered failing seeds are written to a checked-in regression file so CI replays historical counterexamples deterministically.

### 2.2 Structure-Aware Fuzzing with cargo-fuzz (I23)

Coverage-guided fuzzers such as libFuzzer (wrapped by `cargo-fuzz`) instrument branch coverage to steer mutations toward unexplored code paths (see [The Rust Fuzz Book: cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html)).

- **Typed input decoding**: Pairing `cargo-fuzz` with the `arbitrary` crate converts raw fuzzer byte streams into structured ASTs, valid envelopes, or sequences of state-machine transitions (see [rust-fuzz/arbitrary](https://github.com/rust-fuzz/arbitrary)).
- **Differential fuzzing**: Running two implementations (such as a fast indexed query engine and a brute-force reference scan) on identical `Arbitrary` inputs exposes subtle edge-case divergence without requiring manual oracle logic.

### 2.3 Bounded Model Checking with Kani and TLA+ (I24)

Randomized testing samples a finite subset of executions; formal checkers exhaustively explore state spaces up to a bound:

- **Kani Rust Verifier** (see [Kani Documentation](https://model-checking.github.io/kani/)): Compiles Rust verification harnesses into CBMC bit-precise symbolic models, proving absence of panics, arithmetic overflows, unsafe memory violations, and custom `kani::assert` properties across all inputs within configured loop unwind bounds.
- **TLA+** (see [TLA+ Home Page](https://lamport.azurewebsites.net/tla/tla.html)): Models high-level concurrent and distributed protocols (such as lease expiry, quorum failover, and causal sync) before implementation, checking safety invariants and liveness properties over all interleavings of small finite configurations.

## 3. Comparative Summary

| Technique              | Scope                                   | Exploration Method                  | Counterexample Quality        | Best Fit in ID                                      |
| ---------------------- | --------------------------------------- | ----------------------------------- | ----------------------------- | --------------------------------------------------- |
| Proptest / Hypothesis  | Rust / Python unit and stateful models  | Randomized + integrated shrinking   | Minimal, invariant-preserving | Codec round-trips, storage/index equivalence        |
| cargo-fuzz + arbitrary | Parsers, wire decoders, state machines  | Coverage-guided mutation            | Raw corpus seed (minimizable) | Untrusted ingress, wire framing, crash hunting      |
| Kani                   | Rust functions and small state machines | Symbolic bounded model checking     | Exact concrete variable trace | Unsafe blocks, bounds arithmetic, state transitions |
| TLA+                   | Distributed algorithms and protocols    | Explicit-state model checking (TLC) | Shortest failing state trace  | Lease protocols, replication convergence            |

## 4. Design Takeaways for ID

1. **Layer verification by cost**: Run fast Proptest suites on every commit, nightly `cargo-fuzz` campaigns on wire parsers and sync engines, and targeted Kani harnesses on critical unsafe or arithmetic-sensitive modules.
2. **Use reference-model property tests for storage indexes**: Checking every query and fold index against a simple linear scan over generated operation sequences catches subtle cursor and keyset bugs early.
3. **Model distributed lease and sync protocols in TLA+ before locking wire formats**: Exhaustive interleaving checks catch split-brain and clock-skew edge cases that unit tests miss.

## 5. References

1. [Proptest Book](https://proptest-rs.github.io/proptest/intro.html)
2. [Hypothesis Documentation](https://hypothesis.readthedocs.io/en/latest/)
3. [The Rust Fuzz Book: cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html)
4. [Kani Documentation](https://model-checking.github.io/kani/)
5. [TLA+ Home Page](https://lamport.azurewebsites.net/tla/tla.html)
   | Technique | Scope | Exploration Method | Counterexample Quality | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | Proptest / Hypothesis | Rust / Python unit and stateful models | Randomized + integrated shrinking | Minimal, invariant-preserving | Codec round-trips, storage/index equivalence |
   | cargo-fuzz + arbitrary | Parsers, wire decoders, state machines | Coverage-guided mutation | Raw corpus seed (minimizable) | Untrusted ingress, wire framing, crash hunting |
   | Kani | Rust functions and small state machines | Symbolic bounded model checking | Exact concrete variable trace | Unsafe blocks, bounds arithmetic, state transitions |
   | TLA+ | Distributed algorithms and protocols | Explicit-state model checking (TLC) | Shortest failing state trace | Lease protocols, replication convergence |
