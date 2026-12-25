# Research Supplement: Structured Concurrency, Cancellation Safety, and Backpressure in Async Rust (Track D: D34-D36)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track D (D34 structured concurrency task-scope lifetime discipline, D35 Tokio select drop-cancellation hazards and cancel-safe future design, D36 cooperative CancellationToken shutdown and bounded backpressure)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID runs long-lived async Rust daemons multiplexing network streams, storage commits, and peer sync tasks. Unbounded detached tasks or silent partial-read drops introduce subtle state corruption and resource leaks:

1. How does structured concurrency eliminate orphaned background tasks and clarify error propagation boundaries?
2. Why does Rust's drop-based future cancellation create subtle data-loss bugs inside `tokio::select!`, and how are cancel-safe futures distinguished from non-cancel-safe ones?
3. How should ID combine `CancellationToken`, task trackers, and bounded channels to guarantee clean shutdown and end-to-end backpressure?

## 2. Primary Source Findings

### 2.1 Structured Concurrency Lifetime Discipline (D34)

Structured concurrency treats concurrent child tasks like lexical call-stack scopes (nurseries): a parent scope cannot exit until every child task it spawned has either completed or been cancelled and joined (see [Notes on Structured Concurrency](https://vorpus.org/blog/notes-on-structured-concurrency-or-go-statement-considered-harmful/)).

- **Containment of failure and lifetimes**: Unstructured `tokio::spawn` detaches task lifetimes from the caller, allowing tasks to outlive the subsystem that owned their resources or swallow panics silently.
- **Scoped supervision in Rust**: Because Rust lacks true async Drop, emulating nurseries in Tokio relies on explicit `JoinSet` / `TaskTracker` ownership paired with child `CancellationToken` trees and an explicit async `shutdown().await` path.

### 2.2 Drop Cancellation and `tokio::select!` Hazards (D35)

In async Rust, cancelling a future simply drops it at its last `.await` yield point. Inside a `tokio::select!` loop, winning one branch drops all losing branches unless they are pinned and polled across iterations (see [Tokio Select Tutorial](https://tokio.rs/tokio/tutorial/select), [tokio::select! Reference](https://docs.rs/tokio/latest/tokio/macro.select.html), and [Cancelling Async Rust](https://sunshowers.io/posts/cancelling-async-rust/)).

- **Cancel-safe vs. non-cancel-safe operations**: Operations like `mpsc::Receiver::recv` or `TcpListener::accept` hold no partial state across `.await` and are cancel-safe. Multi-step framed reads (`AsyncReadExt::read_exact`, `AsyncBufReadExt::read_line` into a fresh buffer) or partially flushed writes (`write_all`) can discard buffered bytes or leave a stream mid-frame if dropped inside `select!`.
- **Two-phase mitigation**: Either keep partial frame buffers outside the `select!` branch (using `FramedRead` / `BufReader` owned across loop iterations) or isolate stateful I/O into a dedicated task communicating over a cancel-safe bounded channel.

### 2.3 Cooperative Cancellation and Backpressure (D36)

Graceful shutdown requires separating "stop accepting new work" from "drain in-flight commits" (see [tokio_util::sync::CancellationToken](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html)).

- **Hierarchical tokens**: Calling `parent.child_token()` builds a tree where cancelling a space or connection automatically signals all nested sync and subscription tasks without cancelling sibling spaces.
- **Bounded queues and permit reservation**: Using `mpsc::channel(cap)` with `reserve().await` (rather than `unbounded_channel`) propagates backpressure from slow disk or network sinks directly back to the producer, and reserving a send permit before pulling work prevents dropping messages when a branch is cancelled.

## 3. Comparative Summary

| Pattern                          | Prevents Orphan Tasks | Cancel-Safe in `select!`     | Backpressure Behavior           | Recommended Role in ID               |
| -------------------------------- | --------------------- | ---------------------------- | ------------------------------- | ------------------------------------ |
| Detached `tokio::spawn`          | No                    | N/A                          | None unless channel-bounded     | Avoid for subsystem lifecycles       |
| `JoinSet` + `CancellationToken`  | Yes (explicit join)   | Token wait is cancel-safe    | Controlled via bounded channels | Space, relay, and sync supervisors   |
| Inline `read_exact` in `select!` | N/A                   | No (loses partial bytes)     | Blocks loop                     | Replace with persistent framed codec |
| `mpsc::Sender::reserve`          | N/A                   | Yes (permit held until send) | Propagates sink pressure        | Actor and pipeline handoffs          |

## 4. Design Takeaways for ID

1. **Require explicit supervisor ownership for all background loops**: Every long-lived daemon subsystem should own a `JoinSet` (or `TaskTracker`) and a hierarchical `CancellationToken`, exposing an explicit `shutdown().await` method.
2. **Audit every `tokio::select!` branch for cancel safety**: Document the cancel-safety invariant on every `select!` arm, and move multi-step I/O or database transactions into dedicated tasks or pinned futures outside the loop.
3. **Default to bounded channels with permit reservation**: Prohibit `unbounded_channel` on network-facing paths so slow peers or storage stalls apply bounded memory backpressure instead of OOMing the node.

## 5. References

1. [Notes on Structured Concurrency, or: Go Statement Considered Harmful](https://vorpus.org/blog/notes-on-structured-concurrency-or-go-statement-considered-harmful/)
2. [Tokio Tutorial: Select](https://tokio.rs/tokio/tutorial/select)
3. [Tokio Macro Documentation: tokio::select!](https://docs.rs/tokio/latest/tokio/macro.select.html)
4. [tokio_util::sync::CancellationToken Documentation](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html)
5. [Cancelling Async Rust (Rain / sunshowers.io)](https://sunshowers.io/posts/cancelling-async-rust/)
   | Pattern | Prevents Orphan Tasks | Cancel-Safe in `select!` | Backpressure Behavior | Recommended Role in ID |
   | --- | --- | --- | --- | --- |
   | Detached `tokio::spawn` | No | N/A | None unless channel-bounded | Avoid for subsystem lifecycles |
   | `JoinSet` + `CancellationToken` | Yes (explicit join) | Token wait is cancel-safe | Controlled via bounded channels | Space, relay, and sync supervisors |
   | Inline `read_exact` in `select!` | N/A | No (loses partial bytes) | Blocks loop | Replace with persistent framed codec |
   | `mpsc::Sender::reserve` | N/A | Yes (permit held until send) | Propagates sink pressure | Actor and pipeline handoffs |
