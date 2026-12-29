# Rust Property-Based Testing (2025–2026): `proptest` `1.9`–`1.12`, `proptest-state-machine` `0.7`, `test-strategy` `0.4.5`, and `arbtest` vs. `quickcheck` & `bolero` for `id`, `Fleet`, `Super`, and `Roc`

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`research-library-lane3`)
- **Series**: `research-library-lane3-b157-v1`
- **Status**: Living Reference (`2026-12-29`)
- **Related Issues**: `Refs #20785`

## 1. Executive Summary

Property-based testing (PBT) bridges everyday unit tests and heavy coverage-guided fuzzers or formal verifiers. In the Rust ecosystem through late 2026, **`proptest`** remains the dominant general-purpose PBT library—reaching **`1.12.0` on October 10, 2026** with `33.15M+` monthly downloads across `16,397` dependent crates ([Lib.rs — `proptest`](https://lib.rs/crates/proptest); [`proptest/CHANGELOG.md`](https://github.com/proptest-rs/proptest/blob/main/proptest/CHANGELOG.md)). Alongside `proptest` itself, three complementary tools define modern Rust PBT ergonomics and trade-offs:

1. **`proptest-state-machine` (`0.7.0`)**: Model-based sequential state-machine testing (`ReferenceStateMachine` + `StateMachineTest`) for mutating data structures, storage engines, and network protocols ([Proptest Book — State Machine Testing](https://proptest-rs.github.io/proptest/proptest/state-machine.html); [Lib.rs — `proptest-state-machine`](https://lib.rs/crates/proptest-state-machine)).
2. **`test-strategy` (`0.4.5`)**: Proc-macro ergonomics (`#[derive(Arbitrary)]`, `#[proptest]`, `#[strategy(...)]`, `#[weight(...)]`, cross-field `#field` references) that eliminate `proptest!` boilerplate ([`frozenlib/test-strategy`](https://github.com/frozenlib/test-strategy)).
3. **`arbtest`**: Minimalist "imperative property testing" by `matklad` built directly on `arbitrary::Unstructured` byte streams—shrinking raw entropy buffers so the exact same generator scales seamlessly from `cargo test` to `cargo-fuzz` / `bolero` / `LibAFL` ([`matklad/arbtest`](https://github.com/matklad/arbtest); [dcreager.net](https://dcreager.net/2025/05/01-arbtest/)).

For `developing-today/code` (`id`, `Fleet`, `Super`, `Launchpad`, and `Roc` host/runtime layers), pairing `proptest` `1.12` + `test-strategy` for domain-invariant shrinking and `proptest-state-machine` for CRDT/protocol models with `arbtest` / `bolero` for parser and FFI byte-stream harnesses gives high bug-finding yield without paying `proptest`'s compile-time or `ValueTree` overhead everywhere.

## 2. `proptest` 2025–2026 Release Evolution (`1.6` → `1.12.0`)

Although `proptest` describes itself as largely feature-complete under steady maintenance ([Lib.rs — `proptest`](https://lib.rs/crates/proptest)), its `2025`–`2026` releases delivered significant ecosystem upgrades, MSRV bumps, and two notable soundness fixes ([`proptest/CHANGELOG.md`](https://github.com/proptest-rs/proptest/blob/main/proptest/CHANGELOG.md)):

| Release | Date (Verified) | MSRV | Key Verified Changes |
| --- | --- | --- | --- |
| **`1.6.0`** | 2025 | `1.66` | Added `handle-panics` feature (`#525`), early exit when shrinking is disabled (`#520`), most-recent persisted regression run first (`#496`), `wasm32-unknown-unknown` conditional compilation fixes (`#519`), explicit `no_std` + `alloc` handling (`#528`), optional `libm` under `std` (`#524`). |
| **`1.7.0`–`1.8.0`** | 2025 | `1.66` | Upgraded `rand` `0.8` → `0.9` (`1.7.0`); added `Arbitrary for Saturating<T>` (`#585`), 32-bit arithmetic overflow fix (`#596`), and fully qualified macro paths (`#584`). |
| **`1.9.0`** | Oct 26, 2025 | `1.82.0` | Replaced `lazy_static` with `std::sync::LazyLock` (`#546`); added `ProptestResultExt::prop_assume_ok` (`#589`). |
| **`1.10.0`** | Feb 5, 2026 | `1.84.0` | Added memory-efficient subset sampling from ranges without replacement (`#586`); updated `convert_case` to `0.11`. |
| **`1.11.0`** | Mar 24, 2026 | `1.84.0` | Added `bits::u128` and `bits::i128` strategies (`#311`); added `f16` support behind `f16` / `unstable` (`#638`). |
| **`1.12.0`** | Oct 10, 2026 | `1.88.0` | Upgraded `rand` → `0.10` (`RngExt` now required, included in prelude, `#643`), `rand_xorshift` → `0.5`, `bit-set` → `0.11`, `bit-vec` → `0.10` (`#662`). Replaced `rand_chacha` with `chacha20::ChaCha20Rng` while preserving seed formats and seeded RNG output (`#664`). **Soundness fixes**: CPU feature check before `RDRAND` in `hardware-rng` x86/x86_64 `no_std` builds (`#652`) and synchronized panic-hook initialization eliminating a data race on `static mut DEFAULT_HOOK` (`#649` / `#648`). Fixed forked/timeout tests failing to report persisted regressions (`#668`), `Duration` near-max panic (`#657`), and `0.0..=0.0` float range panic (`#647`). Added `#[property_test(proptest_path = ...)]` under `attr-macro` (`#635`). |

## 3. Architecture & Design Trade-Offs: `proptest` vs. `quickcheck`, `arbtest`, and `bolero`

| Dimension | `proptest` (`1.12.0`) + `test-strategy` | `quickcheck` | `arbtest` | `bolero` (`0.13.x`) |
| --- | --- | --- | --- | --- |
| **Generator Model** | Composable `Strategy` values (`prop_map`, `prop_flat_map`, `prop_oneof!`, regex strings); multiple strategies per type without newtypes | Single `Arbitrary` impl per type + global `size` parameter; custom bounds require newtype wrappers | Imperative reads from `arbitrary::Unstructured` byte slice | Unified harness over `TypeGenerator` (`arbitrary` or `proptest` strategies) |
| **Shrinking Architecture** | Stateful **`ValueTree`** retains intermediate generation state; shrinks inputs while preserving combinator invariants automatically | Stateless output-value `Shrink` iterator; manual `Shrink` impls required for custom invariants | Byte-buffer minimization on raw `Unstructured` entropy slice | Delegates shrinking to active engine (`proptest`, `libFuzzer`, `AFL`, `Kani`) |
| **Generation Overhead** | Up to **~10× slower** than `quickcheck` for complex values due to `ValueTree` state retention ([Lib.rs — `proptest`](https://lib.rs/crates/proptest)) | Very fast stateless generation | Minimal overhead; tiny dependency tree & fast compile times ([r/rust — `arbtest`](https://www.reddit.com/r/rust/comments/1awmj7n/arbtest_powerfully_tiny_propertybased_testing/)) | Depends on backend (unit test vs. coverage-guided fuzzer) |
| **Failure Persistence** | Automatic seed persistence in `proptest-regressions/` (most recent replayed first since `1.6.0`); `ChaCha20Rng` deterministic replay | No built-in regression file persistence | Prints failing seed for deterministic replay | Corpus directory replay shared with fuzzers |
| **Stateful Model Testing** | First-class via `proptest-state-machine` (`ReferenceStateMachine` + `StateMachineTest`) | Manual | Imperative action loop inside `arbtest(\|u\| ...)` (often paired with swarm testing) | Manual loop over `Unstructured` / `TypeGenerator` |
| **Compile-Time Cost** | Moderate-to-heavy (`regex-syntax`, `proptest-derive` / `test-strategy` proc macros) | Light | Very light (near-zero macro surface) | Moderate (varies by fuzzing backend) |

### Why `test-strategy` (`0.4.5`) Matters in Practice

Writing complex custom `Strategy` trees with `proptest::prop_compose!` quickly becomes verbose. [`frozenlib/test-strategy`](https://github.com/frozenlib/test-strategy) replaces boilerplate with two proc macros (`#[derive(Arbitrary)]` and `#[proptest]`):
- **Dependent fields (`#field`)**: Writing `#[strategy(0..#y)]` expands to `prop_flat_map`, whereas referencing `#x` inside `#[map(...)]` expands to cheaper `prop_map`.
- **Variant weighting & exclusion**: `#[weight(3)]` biases enum variants, and `#[weight(0)]` cleanly skips variants containing non-`Arbitrary` types without hand-rolling `Strategy`.

### Why `arbtest` Complements `proptest`

`arbtest` follows **imperative property testing**: instead of constructing a declarative `Strategy` tree up front, the test pulls values on demand from `arbitrary::Unstructured` ([`matklad/arbtest`](https://github.com/matklad/arbtest); [dcreager.net](https://dcreager.net/2025/05/01-arbtest/)). Its two biggest strengths are **compile speed** (avoiding `proptest`'s heavy macro/regex graph) and **zero-friction fuzzer promotion**: any `arbitrary::Arbitrary` type exercised in `arbtest` drops straight into `cargo-fuzz` or `bolero` with coverage guidance. Its main quirks are simpler byte-level shrinking (less ergonomic than `proptest` for structured regex strings) and executing the test inside `ArbTest::drop`.

## 4. Failure Modes, Soundness & Cross-Platform / Wasm / Android Implications

### Verified Failure Modes & Open 2026 Issues
- **`rand 0.10` / `bit-set 0.11` SemVer Split (`proptest 1.12.0`)**: Workspaces mixing `proptest 1.12` with crates pinned on `rand 0.8`/`0.9` will compile duplicate `rand` versions; custom `TestRng` code must migrate to `rand 0.10` and `RngExt` ([`proptest/CHANGELOG.md`](https://github.com/proptest-rs/proptest/blob/main/proptest/CHANGELOG.md)).
- **`proptest-state-machine` Zero-Size Underflow (`#671`)**: Passing a sequential size range that can sample `0` triggers a `max_size - 1` underflow panic ([`proptest-rs/proptest` Issues](https://github.com/proptest-rs/proptest/issues)). Always clamp transition sequence ranges to `1..=N`.
- **Forked / Timeout Process Isolation**: `proptest`'s `fork` and `timeout` features rely on `rusty_fork` child processes (unsupported on Wasm and fragile inside Android emulators). Under `cargo-nextest`, which already isolates every test in its own OS process with per-test timeouts, disabling `proptest`'s `fork` feature avoids redundant double-forking and prevents child-process persistence races (even after `#668` fixed persisted failure reporting in `1.12.0`).
- **Wasm & `no_std` Constraints**: `proptest` fixed `wasm32-unknown-unknown` compilation in `1.6.0` (`#519`), requires explicit `no_std` + `alloc` (`#528`), and requires configuring `getrandom` for Wasm targets. However, **`proptest-state-machine` still lacks Wasm build support** as of late 2026 (`#660`, opened July 22, 2026) due to its default `fork` + `timeout` + `bit-set` dependency set.
- **Android Cross-Compilation**: Running `proptest` host-side on Linux x86_64/ARM64 is standard; for on-device Android NDK/JNI tests, disable `default-features` (`fork`, `timeout`) or prefer `arbtest` with deterministic seeds so tests execute cleanly inside Android instrumentation runners without `fork()`.

## 5. Concrete Relevance to `developing-today/code` (`id`, `Fleet`, `Super`, `Launchpad`, `Roc`)

1. **`id` (CRDT / Iroh State Machines & Operation-Path Invariants)**: Use **`proptest-state-machine` (`0.7.0`)** with a simplified `ReferenceStateMachine` (e.g., an in-memory map/log oracle) to test `id`'s document mutations, CRDT convergence, and authz/operation-path invariants across randomized `1..=64` transition sequences—catching sequence-dependent bugs that single-shot unit tests miss. Commit `proptest-regressions/` files to git so every shrunk counterexample becomes a permanent regression gate.
2. **`Fleet` / `Super` / `Launchpad` (Wire Codecs, Config Parsers & ABI Boundaries)**: Use **`arbtest`** (or `bolero` backed by `arbitrary::Unstructured`) for binary protocol codecs, HTTP/3 / NATS frame decoders, and Rust↔Zig / C ABI structs. This keeps `cargo nextest` compile times low and lets the exact same `Arbitrary` generators run under `LibAFL` / `cargo-fuzz` in nightly CI.
3. **`Roc` Platforms & Wasm/Android Targets**: Because `proptest-state-machine` does not yet build on `wasm32-unknown-unknown` (`#660`), keep Wasm-targeted pure-logic property tests on **`proptest` (`default-features = false`, `features = ["std"]`)** or **`arbtest`**, reserving `proptest-state-machine` for native host test suites.
4. **CI Hygiene with `cargo-nextest` & Nix**: Disable `proptest`'s `fork` and `timeout` features in workspace `Cargo.toml` (`default-features = false, features = ["std", "bit-set"]`) when running under `cargo-nextest`, and set `PROPTEST_CASES` higher in nightly Nix/CI runs (`PROPTEST_CASES=1024`) while keeping PR runs fast (`PROPTEST_CASES=64`–`256`).

## 6. Verified Facts vs. Engineering Recommendations

- **Verified Facts**: All `proptest` `1.6`–`1.12.0` release dates, MSRV bumps (`1.82` → `1.84` → `1.88`), `rand 0.10` / `chacha20::ChaCha20Rng` / `bit-set 0.11` upgrades, soundness fixes (`#652` `RDRAND`, `#649` panic hook race), download/dependent counts (`33.15M`/mo, `16,397` crates), open 2026 issues (`#660`, `#671`, `#679`, `#683`), `proptest-state-machine` traits, `test-strategy` macro expansions, and `arbtest`'s `Unstructured` + `Drop` execution model are verified directly from the primary sources cited below.
- **Engineering Recommendations**: Section 5's workspace feature flags (`default-features = false`), `PROPTEST_CASES` CI tiers, and split between `proptest-state-machine` (for `id` state machines) and `arbtest` (for `Fleet`/`Super` codecs) are architectural recommendations for `developing-today/code`, not claims about existing repo configuration.

## 7. Primary Sources & Cross-References

### Primary External Sources
- [`proptest-rs/proptest` — `proptest/CHANGELOG.md` (through `1.12.0`)](https://github.com/proptest-rs/proptest/blob/main/proptest/CHANGELOG.md)
- [`proptest-rs/proptest` — GitHub Issues (`#648`, `#660`, `#671`, `#679`, `#683`)](https://github.com/proptest-rs/proptest/issues)
- [Proptest Book — State Machine Testing (`ReferenceStateMachine`, `StateMachineTest`)](https://proptest-rs.github.io/proptest/proptest/state-machine.html)
- [Lib.rs — `proptest` Crate Metadata (`1.12.0`, Oct 10, 2026)](https://lib.rs/crates/proptest)
- [Lib.rs — `proptest-state-machine` Crate Metadata](https://lib.rs/crates/proptest-state-machine)
- [`frozenlib/test-strategy` — Procedural Macros for `proptest`](https://github.com/frozenlib/test-strategy)
- [`matklad/arbtest` — Minimalist Imperative Property-Based Testing](https://github.com/matklad/arbtest)
- [dcreager.net — "Imperative" Property Testing and the `arbtest` Crate (May 1, 2025)](https://dcreager.net/2025/05/01-arbtest/)
- [r/rust — `arbtest` Design & Shrinking Discussion (`matklad`)](https://www.reddit.com/r/rust/comments/1awmj7n/arbtest_powerfully_tiny_propertybased_testing/)

### Related Lane 3 Catalog Documents
- [Rust Fuzzing (2025–2026): LibAFL `0.16.1`, Bolero `0.13.7`, and `cargo-fuzz`](./rust-fuzzing-2025-2026-libafl-0161-bolero-0137-and-cargo-fuzz-sand-decoupled-sanitizers-llmp-scaling-kani-unified-harnesses-and-abi-parser-fuzzing-for-id-fleet-and-roc-2026.md)
- [Rust Deterministic Simulation Testing (2025–2026): Turmoil `0.7.2`, MadSim, and Moonpool `0.9`](./rust-deterministic-simulation-testing-2025-2026-turmoil-072-fs-io-uring-madsim-fork-tax-and-moonpool-09-for-id-fleet-and-super-2026.md)
- [Rust Concurrency Testing (2025–2026): Shuttle `0.9.12`, Loom `0.7.3`, and Miri GenMC](./rust-concurrency-testing-2025-2026-shuttle-0912-pct-tokio-loom-073-c11-gaps-and-miri-genmc-for-id-fleet-and-roc-2026.md)
- [`cargo-mutants` `25`–`27` (2025–2026): Rust Mutation Testing, In-Diff, Reflinks & Sharding](./cargo-mutants-25-to-27-2025-2026-rust-mutation-testing-in-diff-reflinks-and-sharding-2026.md)
- [`cargo-nextest` `0.9.152`: Process Isolation, Record-Replay, Perfetto & RUSTSEC-2026-0412](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
- [Kani Rust Verifier (ASE 2026): CBMC Contracts, Loop Invariants & `std` Verification](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)
