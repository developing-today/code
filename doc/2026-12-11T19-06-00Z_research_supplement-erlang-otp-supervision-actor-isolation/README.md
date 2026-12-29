# Research Supplement: Erlang/OTP Supervision Trees, Actor Isolation, and Fault Containment (Track A: A40-A42)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track A (A40 Joe Armstrong fault-tolerant isolation and Let It Crash thesis, A41 Erlang/OTP supervision strategies one_for_one, one_for_all, rest_for_one and restart intensity, A42 translating OTP supervision and bounded mailboxes into Rust/Tokio via ractor)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID nodes host multiple concurrent spaces, peer connections, and background sync workers inside one process where a bug or corrupt peer frame in one space must never destabilize unrelated spaces:

1. What architectural invariants make Erlang/OTP's "Let It Crash" philosophy safe rather than reckless?
2. How do OTP's supervision strategies (`one_for_one`, `one_for_all`, `rest_for_one`) and restart-intensity budgets turn transient failures into clean state recovery while escalating persistent faults?
3. Which parts of OTP translate cleanly to Rust/Tokio (for example via `ractor` or supervised tasks), and where does Rust's shared-memory process model diverge?

## 2. Primary Source Findings

### 2.1 Fault Isolation and "Let It Crash" (A40)

Joe Armstrong's 2003 thesis formalizes fault tolerance around three requirements: strict share-nothing process isolation, asynchronous message passing, and external error detection via links/monitors so a second clean process handles recovery (see [Joe Armstrong, Making Reliable Distributed Systems in the Presence of Software Errors (2003)](https://erlang.org/download/armstrong_thesis_2003.pdf)).

- **Clean known-good state**: "Let It Crash" does _not_ mean ignoring expected I/O errors; it means refusing to write defensive recovery code for corrupt internal invariants, instead letting the isolated worker exit and letting its supervisor restart it from a clean persisted checkpoint.

### 2.2 OTP Supervision Strategies and Restart Intensity (A41)

OTP formalizes hierarchical supervision trees with three core restart policies (see [Erlang/OTP Supervisor Design Principles](https://www.erlang.org/doc/system/sup_princ.html), [supervisor Module Reference](https://www.erlang.org/doc/apps/stdlib/supervisor.html), and [gen_server Reference](https://www.erlang.org/doc/apps/stdlib/gen_server.html)):

- **`one_for_one`**: Restart only the failed child (ideal for independent peer connections or isolated space workers).
- **`rest_for_one`**: Restart the failed child and all children started _after_ it (ideal for ordered pipeline dependencies such as storage -> indexer -> query router).
- **`one_for_all`**: Restart all sibling children together when their in-memory states are tightly coupled.
- **Restart intensity (`max_restarts` in `max_seconds`)**: If a child crashes faster than the configured budget, the supervisor stops thrashing and escalates failure to _its_ parent supervisor.

### 2.3 Translating OTP to Rust (`ractor` and Tokio) (A42)

Rust actor frameworks like `ractor` bring OTP-style typed actors, supervision links, and RPC calls to Tokio (see [slawlor/ractor Repository](https://github.com/slawlor/ractor)).

- **Key Rust difference**: Unlike the BEAM VM's preemptive per-process heaps and GC, Rust tasks share one OS address space and cooperate on a Tokio executor; a single panicking task holding a `Mutex` can poison shared locks, and blocking CPU loops can starve sibling tasks. Effective Rust fault containment therefore minimizes shared mutable locks, uses message passing over bounded channels, catches task panics at supervisor boundaries (`JoinError::is_panic()`), and persists authoritative state in durable storage rather than long-lived in-memory caches.

## 3. Comparative Summary

| OTP Concept                    | Purpose                      | Rust / Tokio Equivalent                | Caveat in Rust                                                  |
| ------------------------------ | ---------------------------- | -------------------------------------- | --------------------------------------------------------------- |
| Share-nothing process          | Isolate corrupt state        | Owned task state + channels            | Shared `Arc<Mutex<_>>` breaks isolation                         |
| `one_for_one` / `rest_for_one` | Scoped restart topology      | Supervisor loop + `JoinSet` / `ractor` | Requires explicit restart-intensity budget                      |
| `gen_server` mailbox           | Serialized state transitions | Bounded `mpsc` actor loop              | Must bound queue size (BEAM mailboxes are unbounded by default) |

## 4. Design Takeaways for ID

1. **Isolate each space and peer session behind a supervised boundary**: Catch `JoinError` panics and unexpected exits per space/peer worker so one malformed peer or extension failure restarts cleanly from disk without taking down the daemon.
2. **Enforce restart-intensity budgets and exponential backoff**: Never restart a crashing worker in a tight infinite loop; escalate to degraded/quarantined space status after exceeding `max_restarts` within the window.
3. **Keep authoritative state durable and lock-free across subsystems**: Communicate between storage, sync, and UI subsystems via typed bounded channels rather than shared `Arc<Mutex<_>>` graphs that can poison on panic.

## 5. References

1. [Joe Armstrong, Making Reliable Distributed Systems in the Presence of Software Errors (2003)](https://erlang.org/download/armstrong_thesis_2003.pdf)
2. [Erlang/OTP Design Principles: Supervisor Behaviour](https://www.erlang.org/doc/system/sup_princ.html)
3. [Erlang/OTP stdlib: supervisor Module](https://www.erlang.org/doc/apps/stdlib/supervisor.html)
4. [Erlang/OTP stdlib: gen_server Module](https://www.erlang.org/doc/apps/stdlib/gen_server.html)
5. [slawlor/ractor: Rust Actor Framework](https://github.com/slawlor/ractor)

- **Clean known-good state**: "Let It Crash" does _not_ mean ignoring expected I/O errors; it means refusing to write defensive recovery code for corrupt internal invariants, instead letting the isolated worker exit and letting its supervisor restart it from a clean persisted checkpoint.
- **`rest_for_one`**: Restart the failed child and all children started _after_ it (ideal for ordered pipeline dependencies such as storage -> indexer -> query router).
- **Restart intensity (`max_restarts` in `max_seconds`)**: If a child crashes faster than the configured budget, the supervisor stops thrashing and escalates failure to _its_ parent supervisor.
  | OTP Concept | Purpose | Rust / Tokio Equivalent | Caveat in Rust |
  | --- | --- | --- | --- |
  | Share-nothing process | Isolate corrupt state | Owned task state + channels | Shared `Arc<Mutex<_>>` breaks isolation |
  | `one_for_one` / `rest_for_one` | Scoped restart topology | Supervisor loop + `JoinSet` / `ractor` | Requires explicit restart-intensity budget |
  | `gen_server` mailbox | Serialized state transitions | Bounded `mpsc` actor loop | Must bound queue size (BEAM mailboxes are unbounded by default) |
