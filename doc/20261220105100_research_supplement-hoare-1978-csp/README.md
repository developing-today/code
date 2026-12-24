# Research Supplement: Hoare (1978) -- Communicating Sequential Processes (CSP)

- **Batch / Track / Cells**: `21513-b439` / Track A / `A583-A585`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - C. A. R. Hoare, "Communicating Sequential Processes", _Communications of the ACM_, Vol. 21, No. 8, August 1978, pp. 666-677 (`https://doi.org/10.1145/359576.359585`)
  - Carnegie Mellon University archive PDF: `https://www.cs.cmu.edu/~crary/819-f09/Hoare78.pdf`

## 1. Core Thesis: Input, Output, and Parallel Composition as Primitives

Hoare (1978) proposes that input, output, and parallel composition of isolated sequential processes are fundamental program-structuring primitives -- on par with assignment and sequential composition -- capable of subsuming coroutines, subroutines, monitors, classes, and iterative arrays without shared mutable memory.

## 2. Notation and Four Defining Properties

In the 1978 notation, a fixed collection of named sequential processes is composed in parallel as `[west::DISASSEMBLE || X::COPY || east::ASSEMBLE]`, where `dest ! expr` sends a value to process `dest` and `src ? var` receives a value from process `src`.

1. **No Shared Mutable Variables**: Each process owns its local variables exclusively; cross-process interaction occurs solely through explicit message passing, eliminating data races by construction.
2. **Synchronous, Unbuffered Rendezvous**: Communication completes only when both sender (`dest ! expr`) and receiver (`src ? var`) are ready simultaneously. Buffering is not built into the transport; where a bounded buffer is needed, it is written as an explicit intermediate process, unifying synchronization and backpressure.
3. **Input-Guarded Nondeterministic Alternatives**: Extending Dijkstra's guarded commands, CSP permits an input command to appear inside a guard. A process can wait on multiple communication partners simultaneously and execute whichever ready branch is chosen nondeterministically.
4. **Compositional Termination**: An input guard whose named partner process has terminated automatically fails. When all guards of a repetitive command fail, the loop terminates cleanly, propagating structured shutdown across a process network without out-of-band cancellation signals.

## 3. Evolution from Language to Process Algebra

The 1978 paper introduced CSP as a concurrent programming notation with direct process-to-process naming (no first-class channels). Subsequent work by Brookes, Hoare, and Roscoe (1984) and Hoare's 1985 book refined CSP into a formal process algebra with named channels and automated refinement checking, directly influencing Occam, Limbo, Go channels, and structured message-passing architectures.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URLs resolve, and run repository markdown/doc checks if configured.
