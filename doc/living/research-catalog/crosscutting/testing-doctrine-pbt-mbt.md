# Testing Doctrine (PBT, MBT, Fuzzing, Mutation Testing & Named Oracles)

- **Status:** `Deep Research Complete`
- **Category:** `crosscutting` (Lane 3 — Languages, Apps & Runtimes)
- **Tracking Issue(s):** `AGENTS.md`, `#20785`, `#27622`, `#27678`
- **Related Entries:** [`version-algebra-git-tags.md`](../topics-concepts/version-algebra-git-tags.md), [`drive-patch-exchange-v2.md`](../protocols-standards/drive-patch-exchange-v2.md), [`roc-zig-compiler-rewrite-2026-10x-codegen-shrink-canonical-ir-and-rust-host-model-2026.md`](../languages-and-runtimes/roc-zig-compiler-rewrite-2026-10x-codegen-shrink-canonical-ir-and-rust-host-model-2026.md)
- **Last Updated:** `2026-12-29`
- **Next Refresh:** `2027-03-20`

## 1. Executive Summary

Repository-wide verification doctrine (`AGENTS.md` / `doc/agents/testing-doctrine.md`) mandates **property-based testing (PBT)** wherever code obeys algebraic or safety invariants, **model-based testing (MBT)** whenever a specification or reference state machine exists, and **explicitly named oracles** in every automated test. Expanding beyond basic `proptest` and seeded JS MBT drivers, modern Rust verification forms a four-tier defense: **stable PBT (`proptest`)**, **coverage-guided property fuzzing (`bolero` / `cargo-fuzz` + `arbitrary`)**, **concurrency permutation testing (`loom`)**, and **mutation testing (`cargo-mutants`)** to audit whether tests actually catch injected behavioral bugs.

## 2. Verification Tiers & Tool Matrix (Rust & Node/JS)

| Verification Tier                    | Primary Tool(s)                                                                                                                                                                                                                                      | Toolchain / Speed                                                                                     | What It Catches That Lower Tiers Miss                                                                                                                            |
| :----------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Property-Based Testing (PBT)**  | `proptest` (Rust), seeded Node PBT (`test/store-discovery.test.mjs`)                                                                                                                                                                                 | Stable Rust, runs in `cargo test` / `cargo nextest`; automatic shrinking + persisted regression files | Edge-case invariant breaks across structured inputs (round-trips, monotonicity, idempotence)                                                                     |
| **2. Model-Based Testing (MBT)**     | `proptest-state-machine`, custom 1,000-step deterministic Node/Rust state drivers                                                                                                                                                                    | Stable, deterministic seeds                                                                           | Multi-step protocol / persistence state divergence against a simplified reference model                                                                          |
| **3. Coverage-Guided Fuzzing**       | [`cargo-fuzz`](https://github.com/evshary/rust_fuzzy_examples/blob/main/README.md) (libFuzzer, nightly), [`bolero`](https://blog.nikosbaxevanis.com/2023/12/15/fuzzing-meets-property-testing/) (unified PBT + libFuzzer/AFL/Honggfuzz), `arbitrary` | Nightly for coverage instrumentation; corpus replay works in regular CI                               | Deep parser branches, panics, OOMs, and state-space corners random PBT generators rarely reach                                                                   |
| **4. Mutation & Concurrency Audits** | [`cargo-mutants`](https://atsqa.org/tools/model-based-specialized-testing) (MIT; works with `cargo nextest` + incremental PR diffs), `loom`                                                                                                          | Periodic / PR-diff CI; slower than unit tests                                                         | Weak assertions ("tautological tests") that achieve high `cargo-llvm-cov` line coverage without detecting flipped logic; rare lock/atomic interleavings (`loom`) |

## 3. Repository Doctrine & Operational Rules

- **Named Oracles**: Every automated test must state _what_ ground truth it checks (e.g., differential reference model, RFC wire spec, round-trip identity, fail-closed `403`/`503` contract).
- **Zero-Test & CI-Gated Guards**: Never treat a `0 tests run` pass as green; enforce `running N > 0, 0 failed` in CI and Drive patch verification, and never mark uncompiled/environment-blocked patches as verified (`compiled_by_producer: false`).
- **Incremental Mutation Auditing**: Running `cargo mutants --in-diff` on PRs modifying high-risk crates (`id-caps`, `id-core`, `fleet` consensus/watchdog logic) catches missing negative assertions (e.g., accidentally permitting duplicate JSON keys or widening capability ceilings) without incurring full-workspace mutation cost.

## 4. Actionable Relevance to `developing-today/code`

1. **Wire `bolero` / `cargo-fuzz` to `id_caps::world_caps::parse_wants`**: Fuzz the duplicate-key JSON parser and `MAX_WANTS_BYTES` / `MAX_ARGS_BYTES` boundaries with `arbitrary` structured inputs.
2. **PR-Scoped `cargo-mutants` Gate**: Pilot `cargo mutants` with `cargo nextest` on `pkgs/id/crates/id-caps` so all 7 `CapErrorCode` refusal paths are proven mutant-killing.
3. **Seeded Determinism**: Persist failing PBT/MBT seeds in regression files so flaky failures become permanent deterministic regression tests.

## 5. Primary Sources & Repository References

- Repository Doctrine: `AGENTS.md`, `doc/agents/testing-doctrine.md`, `memory/topics/testing-doctrine-2026-11-04.md`
- [GitHub — Rust Fuzzing & Property Testing Guide (`cargo-fuzz`, `bolero`, `proptest`, `loom`)](https://github.com/evshary/rust_fuzzy_examples/blob/main/README.md)
- [Nikos Baxevanis — Fuzzing Meets Property Testing (`bolero`)](https://blog.nikosbaxevanis.com/2023/12/15/fuzzing-meets-property-testing/)
- [AT*SQA — Rust Testing & Mutation Tools (`cargo-mutants`, `cargo-fuzz`, `cargo-llvm-cov`)](https://atsqa.org/tools/model-based-specialized-testing)
