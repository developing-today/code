# Research Supplement: Differential Testing, Metamorphic Oracles, and Fuzz Shrinking (Track I: I43-I45)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track I (I43 differential testing against simple reference implementations to catch index, query, and codec bugs, I44 metamorphic testing relations when no simple ground-truth oracle exists, I45 combining differential and metamorphic checks with proptest and cargo-fuzz shrinking in Rust)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Writing example-based unit tests for complex stateful subsystems (ID's tag query planner, incremental indexer, CRDT merge engine, or binary framing codec) requires manually computing expected outputs for every case -- missing subtle interactions across long operation sequences. Differential and metamorphic testing solve the **test oracle problem**:

1. How does differential testing use a tiny, obviously-correct naive model (e.g., `BTreeMap` linear scan) as an oracle for a fast, optimized implementation?
2. How do metamorphic relations verify search, ranking, and query engines when even a naive oracle is hard to write?
3. How do `proptest` shrinking and `cargo-fuzz` corpus minimization turn 500-step random failures into tiny 3-line Rust regression tests?

## 2. Primary Source Findings

### 2.1 Differential Testing Against Reference Models (I43)

In differential testing, the same randomly generated sequence of operations is executed against two implementations -- typically a fast production engine (indexed, cached, incremental, or persisted on disk) and a slow, 50-line in-memory reference model (e.g., `Vec` / `BTreeMap` brute-force scan) -- asserting identical outputs after every step. SQLite's renowned test suite uses differential testing across multiple query planners and storage configurations (including comparing indexed vs. unindexed table scans) to catch optimizer bugs (see [How SQLite Is Tested](https://www.sqlite.org/testing.html)).

- **High leverage for ID**: Comparing ID's indexed tag/document query engine against a brute-force scan over all documents catches stale-index, deletion-tombstone, and boundary-pagination bugs immediately without hand-crafting test assertions.

### 2.2 Metamorphic Testing Relations (I44)

When no simple reference implementation exists (e.g., full-text relevance ranking, graph layout, or fuzzy search scoring), **metamorphic testing** verifies algebraic invariants between related inputs and outputs:

- **Order invariance**: Inserting documents in permutation A vs. permutation B produces identical query result sets.
- **Monotonicity / subset inclusion**: Narrowing a query with an additional `AND tag:foo` filter must return a subset of the unfiltered query; adding a matching document must never decrease the result count.
- **Round-trip and idempotence**: `decode(encode(x)) == x`, `compact(compact(doc)) == compact(doc)`, and re-applying an already-seen CRDT update leaves state bit-for-bit unchanged.

### 2.3 `proptest` Shrinking and `cargo-fuzz` Integration (I45)

- **`proptest`**: Generates structured Rust enums representing stateful API commands (e.g., `CreateDoc`, `AddTag`, `DeleteTag`, `Compact`, `Query`), runs them against both the real store and the naive model, and automatically shrinks failing command sequences down to the minimal failing reproduction, saving regression seeds in `proptest-regressions/` (see [The Proptest Book](https://proptest-rs.github.io/proptest/intro.html) and [proptest Repository](https://github.com/proptest-rs/proptest)).
- **`cargo-fuzz` (libFuzzer)**: Uses coverage-guided mutation to explore deep parser/decoder branches that random generators rarely reach, and pairs with `cargo fuzz tmin` to minimize crashing inputs (see [Rust Fuzz Book: cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html) and [cargo-fuzz Repository](https://github.com/rust-fuzz/cargo-fuzz)).

## 3. Design Implications for ID

| Subsystem in ID                       | Recommended Oracle Pattern                                              | Tooling & CI Cadence                                           |
| :------------------------------------ | :---------------------------------------------------------------------- | :------------------------------------------------------------- |
| Tag / metadata query engine           | Differential test vs. brute-force `BTreeMap` scan                       | `proptest` stateful command sequences in `cargo test`          |
| Wire framing & Markdown/query parsers | Round-trip (`decode(encode(x)) == x`) + panic-freedom                   | `cargo-fuzz` nightly + checked-in crash corpus in `cargo test` |
| Full-text / fuzzy search              | Metamorphic relations (subset filtering, permutation invariance)        | `proptest` in PR CI                                            |
| CRDT / sync engine                    | Commutativity, associativity, idempotence across random delivery orders | `proptest` + deterministic seed replay                         |

## 4. Open Questions and Follow-Up Hooks

- Which single stateful module in `pkgs/id` (e.g., tag index or document store) would get the highest bug-finding ROI from a 100-line `proptest` differential model test?
- Should every `cargo-fuzz` crash artifact discovered in nightly runs be promoted into a permanent unit test fixture so regressions can never recur?

## 5. Primary Sources

1. [The Proptest Book](https://proptest-rs.github.io/proptest/intro.html)
2. [proptest Repository](https://github.com/proptest-rs/proptest)
3. [The Rust Fuzz Book: `cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html)
4. [cargo-fuzz Repository](https://github.com/rust-fuzz/cargo-fuzz)
5. [How SQLite Is Tested](https://www.sqlite.org/testing.html)
   | Subsystem in ID | Recommended Oracle Pattern | Tooling & CI Cadence |
   | :--- | :--- | :--- |
   | Tag / metadata query engine | Differential test vs. brute-force `BTreeMap` scan | `proptest` stateful command sequences in `cargo test` |
   | Wire framing & Markdown/query parsers | Round-trip (`decode(encode(x)) == x`) + panic-freedom | `cargo-fuzz` nightly + checked-in crash corpus in `cargo test` |
   | Full-text / fuzzy search | Metamorphic relations (subset filtering, permutation invariance) | `proptest` in PR CI |
   | CRDT / sync engine | Commutativity, associativity, idempotence across random delivery orders | `proptest` + deterministic seed replay |
