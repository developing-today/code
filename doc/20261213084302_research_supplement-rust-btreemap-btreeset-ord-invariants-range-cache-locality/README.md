# Research Supplement: Rust `std::collections::BTreeMap` -- `Ord` Invariants & Ordered Iteration

- **Batch**: `21513-b102` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D133`-`D135`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Rust standard-library ordered B-tree map invariants, iteration complexity guarantees, and interior-mutation failure semantics from [Rust std::collections::BTreeMap](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Total-Order `Ord` Requirement & Iteration Complexity

- **Total Order (`Ord`)**: `BTreeMap<K, V>` stores entries in ascending key order and requires `K: Ord` (a strict total order: reflexive, antisymmetric, transitive, and consistent with `Eq` and `PartialOrd`). Types like `f64` (which only implement `PartialOrd` due to `NaN`) cannot directly serve as keys without a total-order wrapper.
- **Ordered Iteration Complexity**: Iterators produced by `BTreeMap::iter`, `into_iter`, `keys`, and `values` yield entries in deterministic key order and take **worst-case logarithmic (`O(log n)`)** and **amortized constant (`O(1)`)** time per yielded item.
- **Deterministic Serialization & Range Queries**: Unlike `HashMap` (whose iteration order is randomized per `RandomState` seed), `BTreeMap` provides deterministic iteration order out of the box and supports efficient range slicing (`range(start..end)`), minimum/maximum lookup (`first_key_value`, `last_key_value`), and ordered removal (`pop_first`, `pop_last`).

### 2.2 Key Immutability & Logic-Error Encapsulation

- **Logic Error on Order Mutation**: Modifying a key while it resides in a `BTreeMap` (via `Cell`, `RefCell`, global state, I/O, or `unsafe`) so that its `Ord` ordering relative to any other key changes is a **logic error**.
- **Memory-Safety Boundary**: Rust guarantees that violating the `Ord` invariant **cannot cause Undefined Behavior (UB)**; the unspecified consequences (which may include panics, incorrect lookups, aborts, memory leaks, or non-termination) are strictly encapsulated to the `BTreeMap` instance that observed the logic error.

## 3. Architecture & Operational Guardrails

| Hazard                                                            | Root Cause                                                                     | Guardrail                                                                                                            |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------- |
| Non-transitive custom `Ord` causes missing keys or infinite loops | Hand-written `Ord` / `PartialOrd` violates transitivity or disagrees with `Eq` | Prefer `#[derive(PartialEq, Eq, PartialOrd, Ord)]` or test custom `Ord` with property tests over triples `(a, b, c)` |
| Flaky snapshot tests or non-reproducible build artifacts          | Using `HashMap` where deterministic key ordering is required                   | Use `BTreeMap` for config serialization, manifest generation, and snapshot-tested maps                               |
| Unreachable entries after interior mutation of a key              | Key struct embeds `Cell`/`RefCell` fields compared inside `Ord`                | Keep ordering fields strictly immutable while inserted, or `remove` -> mutate -> `insert` explicitly                 |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [BTreeMap in std::collections -- Rust Documentation](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Flaky snapshot tests or non-reproducible build artifacts | Using `HashMap` where deterministic key ordering is required | Use `BTreeMap` for config serialization, manifest generation, and snapshot-tested maps |
  | Unreachable entries after interior mutation of a key | Key struct embeds `Cell`/`RefCell` fields compared inside `Ord` | Keep ordering fields strictly immutable while inserted, or `remove` -> mutate -> `insert` explicitly |
