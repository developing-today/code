# Supplement — Deterministic Multiplayer Simulation Testing (`id-sim`) & Seeded Fault Injection

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track I record, §1.2 & §1.4 (`id world test-matrix` & `id-sim`) — [`doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md`](../2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md)
- **Cells covered:** `I19`–`I21` (batch `21513-b18`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §5 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track I §1.4 proposes **`id-sim`**, a deterministic multiplayer simulation harness that runs an entire multi-node ID cluster (hub + P2P peers + slow mobile clients) inside a single deterministic process driven by a seeded PRNG so network partitions, packet reordering, clock skew, and crash-restarts reproduce bit-for-bit from a single 64-bit seed. This supplement anchors `id-sim`'s design in five primary distributed-systems testing frameworks.

## 2. Single-process deterministic simulation — FoundationDB, Tokio `turmoil` & TigerBeetle VOPR (`I19`)

- **FoundationDB Simulation Testing (source S1):** Replaces real sockets, disk I/O, timers, and randomness behind an abstract runtime layer so an entire distributed database cluster runs in a single thread with simulated time. Because time advances instantaneously when all actors are idle, hours of simulated failover and partition recovery execute in seconds, and any invariant failure replays identically from its PRNG seed.
- **Tokio `turmoil` (source S2):** Brings deterministic network simulation directly to Rust/Tokio async code: spawns simulated hosts in one process, intercepts TCP/UDP traffic with configurable latency, packet loss, and asymmetric partitions (`partition(a, b)` / `repair(a, b)`), and steps virtual time deterministically.
- **TigerBeetle VOPR (source S3):** Extends simulation to storage-level faults (torn writes, misdirected I/O, bit flips, grey failures, crash recovery) and continuously checks state-machine safety and liveness invariants across thousands of seeded fuzz runs per commit.

## 3. Consistency oracles & failure shrinking — Jepsen & `proptest` (`I20`)

- **Jepsen Consistency Models (source S4):** Formalizes the hierarchy of distributed safety guarantees (Strict Serializability, Linearizability, Sequential Consistency, Causal Consistency, Read Committed) and checks recorded client invocation/completion histories against formal models to catch subtle anomalies that unit tests miss.
- **Rust `proptest` (source S5):** Generates structured random operation sequences and automatically **shrinks** any failing multi-step trace down to the minimal counterexample sequence while persisting failing seeds for regression suites.

## 4. Concrete `id-sim` architecture blueprint (`I21`)

| `id-sim` Layer          | Concrete Mechanism                                                             | Invariant Verified                                                              | Source |
| :---------------------- | :----------------------------------------------------------------------------- | :------------------------------------------------------------------------------ | :----- |
| **Virtual clock & RNG** | Single seeded PRNG + monotonic virtual clock injected via host traits          | Identical replay of any failing multiplayer run from one `u64` seed             | S1, S3 |
| **Simulated network**   | `turmoil`-style host mesh with asymmetric partitions, jitter, and drops        | Reconnect consistency proofs, cursor resume, and CRDT/journal convergence       | S2     |
| **History oracle**      | Recorded `(client, op, invoke_t, ok_t, result)` transcript checked per session | Causal ordering of journal tips, zero-leak capability filtering, no lost writes | S4     |
| **Shrinking harness**   | `proptest` strategy over scripted peer joins, offline edits, and revocations   | Minimal reproducible failure transcript saved as a CI regression test           | S5     |

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** FoundationDB Documentation — _Testing & Deterministic Simulation_: <https://apple.github.io/foundationdb/testing.html>
- **S2:** Tokio — _`turmoil` (Framework for Developing and Testing Distributed Systems)_: <https://github.com/tokio-rs/turmoil>
- **S3:** TigerBeetle Documentation — _VOPR (Viewstamped Operation Replication Simulator)_: <https://docs.tigerbeetle.com/about/vopr/>
- **S4:** Jepsen — _Consistency Models_: <https://jepsen.io/consistency>
- **S5:** `proptest-rs` — _Property-Based Testing for Rust_: <https://github.com/proptest-rs/proptest>
  | `id-sim` Layer | Concrete Mechanism | Invariant Verified | Source |
  | :--- | :--- | :--- | :--- |
  | **Virtual clock & RNG** | Single seeded PRNG + monotonic virtual clock injected via host traits | Identical replay of any failing multiplayer run from one `u64` seed | S1, S3 |
  | **Simulated network** | `turmoil`-style host mesh with asymmetric partitions, jitter, and drops | Reconnect consistency proofs, cursor resume, and CRDT/journal convergence | S2 |
  | **History oracle** | Recorded `(client, op, invoke_t, ok_t, result)` transcript checked per session | Causal ordering of journal tips, zero-leak capability filtering, no lost writes | S4 |
  | **Shrinking harness** | `proptest` strategy over scripted peer joins, offline edits, and revocations | Minimal reproducible failure transcript saved as a CI regression test | S5 |
- **S1:** FoundationDB Documentation — _Testing & Deterministic Simulation_: <https://apple.github.io/foundationdb/testing.html>
- **S2:** Tokio — _`turmoil` (Framework for Developing and Testing Distributed Systems)_: <https://github.com/tokio-rs/turmoil>
- **S3:** TigerBeetle Documentation — _VOPR (Viewstamped Operation Replication Simulator)_: <https://docs.tigerbeetle.com/about/vopr/>
- **S4:** Jepsen — _Consistency Models_: <https://jepsen.io/consistency>
- **S5:** `proptest-rs` — _Property-Based Testing for Rust_: <https://github.com/proptest-rs/proptest>
