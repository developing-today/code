# Research Supplement: Rust `std::collections::HashMap` -- `RandomState`, SipHash 1-3 & `Eq`/`Hash` Invariants

- **Batch**: `21513-b100` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D130`-`D132`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Rust standard-library hash table mechanics, HashDoS resistance, and key-trait contracts from [Rust std::collections::HashMap](https://doc.rust-lang.org/std/collections/struct.HashMap.html) and [Rust std::collections::hash_map::RandomState](https://doc.rust-lang.org/std/collections/hash_map/struct.RandomState.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 SwissTable Implementation & `RandomState` (`SipHash 1-3`)

- **Table Structure**: `std::collections::HashMap` is implemented with **quadratic probing and SIMD lookup** (hashbrown / SwissTable).
- **Default HashDoS Resistance**: By default, `HashMap` uses `RandomState` backed by **SipHash 1-3** (subject to change across Rust releases), seeded per `RandomState` instance from host OS randomness without blocking. Two distinct `RandomState` instances produce different hash outputs for the same key, defending against algorithmic complexity (HashDoS) attacks on untrusted input.
- **Custom Hashers**: Because SipHash 1-3 trades raw speed on tiny integer keys or very long strings for DoS resistance, trusted internal maps can swap in a faster `BuildHasher` via `HashMap::with_hasher` or `HashMap::with_capacity_and_hasher` -- **only** when keys are not attacker-controlled.

### 2.2 Mandatory `Eq` + `Hash` Invariants & Logic Errors

Any custom `PartialEq` / `Eq` / `Hash` implementation (outside `#[derive(PartialEq, Eq, Hash)]`) must strictly uphold two invariants:

1. **Hash Consistency**: `k1 == k2 -> hash(k1) == hash(k2)`. Equal keys must produce identical hashes.
2. **Key Immutability While Inserted**: Mutating a key (via interior mutability such as `Cell`/`RefCell`, global state, I/O, or `unsafe`) in a way that alters its `Hash` or `Eq` result while stored in a `HashMap` is a **logic error**. While Rust guarantees memory safety (encapsulating unspecified behavior to that `HashMap`), lookups, removals, and iterations can silently lose entries or duplicate keys.

## 3. Architecture & Operational Guardrails

| Hazard                                                     | Root Cause                                                                                                     | Guardrail                                                                                           |
| ---------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| HashDoS CPU exhaustion on public APIs                      | Replacing default `RandomState` with a non-cryptographic hasher (e.g., FxHash/FNV) on attacker-controlled keys | Keep `RandomState` (or a keyed DoS-resistant hasher) for all maps keyed by external/untrusted input |
| Non-deterministic iteration order breaking snapshots/tests | Serializing `HashMap` iteration directly (which varies per `RandomState` seed)                                 | Sort keys or use `BTreeMap` whenever deterministic serialization or snapshot stability is required  |
| "Phantom" unreachable keys after interior mutation         | Using a key type with `Cell`/`RefCell` fields included in `Hash` or `Eq`                                       | Derive `Hash`/`Eq` only over immutable identity fields, or remove-mutate-reinsert keys explicitly   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [HashMap in std::collections -- Rust Documentation](https://doc.rust-lang.org/std/collections/struct.HashMap.html)
- [RandomState in std::collections::hash_map -- Rust Documentation](https://doc.rust-lang.org/std/collections/hash_map/struct.RandomState.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | HashDoS CPU exhaustion on public APIs | Replacing default `RandomState` with a non-cryptographic hasher (e.g., FxHash/FNV) on attacker-controlled keys | Keep `RandomState` (or a keyed DoS-resistant hasher) for all maps keyed by external/untrusted input |
  | Non-deterministic iteration order breaking snapshots/tests | Serializing `HashMap` iteration directly (which varies per `RandomState` seed) | Sort keys or use `BTreeMap` whenever deterministic serialization or snapshot stability is required |
  | "Phantom" unreachable keys after interior mutation | Using a key type with `Cell`/`RefCell` fields included in `Hash` or `Eq` | Derive `Hash`/`Eq` only over immutable identity fields, or remove-mutate-reinsert keys explicitly |
