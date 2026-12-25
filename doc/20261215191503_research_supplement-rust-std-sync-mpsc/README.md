# Research Supplement: Rust `std::sync::mpsc` Channels

- **Batch**: `21513-b219` (`code-producer-seat`)
- **Track / Tasks**: Track D (`D289`, `D290`, `D291`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Rust Standard Library, `std::sync::mpsc`: https://doc.rust-lang.org/std/sync/mpsc/index.html
  - Rust Standard Library, `std::sync::mpsc::sync_channel`: https://doc.rust-lang.org/beta/std/sync/mpsc/fn.sync_channel.html

## 1. Asynchronous vs. Synchronous Bounded Channels (D289)

`std::sync::mpsc` provides multi-producer, single-consumer (MPSC) FIFO queue primitives across three core types: `Sender<T>`, `SyncSender<T>`, and `Receiver<T>`. Both sender types are `Clone` (multi-producer), whereas `Receiver<T>` can only be owned by a single thread at a time (single-consumer).

| Constructor                              | Return Tuple                   | Buffering & Send Semantics                                                                                                      |
| :--------------------------------------- | :----------------------------- | :------------------------------------------------------------------------------------------------------------------------------ |
| `channel::<T>()`                         | `(Sender<T>, Receiver<T>)`     | Conceptually unbounded FIFO buffer; `Sender::send` is asynchronous and never blocks waiting for buffer capacity.                |
| `sync_channel::<T>(bound)` (`bound > 0`) | `(SyncSender<T>, Receiver<T>)` | Fixed-capacity pre-allocated FIFO buffer of size `bound`; `SyncSender::send` blocks once the buffer is full until a slot opens. |
| `sync_channel::<T>(0)`                   | `(SyncSender<T>, Receiver<T>)` | **Rendezvous channel**: zero buffer capacity; each `send` blocks until the receiver atomically receives the handed-off message. |

## 2. Receive Modes, Non-Blocking Operations, and Iterators (D290)

`Receiver<T>` and `SyncSender<T>` expose both blocking and non-blocking operations with typed error enums:

- **`Receiver::recv()`**: Blocks until a message arrives or all senders disconnect (`Result<T, RecvError>`).
- **`Receiver::try_recv()`**: Non-blocking poll returning `Err(TryRecvError::Empty)` or `Err(TryRecvError::Disconnected)`.
- **`Receiver::recv_timeout(timeout)`**: Blocks up to a `Duration`, returning `Err(RecvTimeoutError::Timeout)` or `Err(RecvTimeoutError::Disconnected)`.
- **`SyncSender::try_send(value)`**: Non-blocking send returning `Err(TrySendError::Full(value))` or `Err(TrySendError::Disconnected(value))` while returning ownership of the unsent value.
- **Iteration**: `iter()` (`Iter`), `into_iter()` (`IntoIter`), and `try_iter()` (`TryIter`) adapt a `Receiver<T>` into blocking or non-blocking message streams that terminate cleanly once all senders are dropped.

## 3. Disconnection Semantics and Failure Propagation (D291)

- **Sender-side disconnect**: When the `Receiver<T>` is dropped, subsequent `send()` calls return `Err(SendError(value))` (giving back ownership of `value`) and `try_send()` returns `Err(TrySendError::Disconnected(value))`.
- **Receiver-side disconnect**: When **every** cloned `Sender<T>` / `SyncSender<T>` is dropped, the receiver drains any buffered messages in FIFO order and then returns `Err(RecvError)` (or `TryRecvError::Disconnected` / `RecvTimeoutError::Disconnected`).
- **Panic propagation pattern**: Because unwrapping channel errors propagates unexpected thread death to peer threads, forgetting to drop a retained original `tx` clone in the parent thread is a classic deadlock bug when looping on `rx.iter()`.

## 4. Implementation Checklist for Spec-Gen Tooling

- Prefer `sync_channel(bound)` over unbounded `channel()` in producer/consumer pipelines where backpressure is required to cap memory growth.
- Drop the original `Sender` after spawning worker clones if the consumer relies on `rx.iter()` termination to detect completion.
- Use `sync_channel(0)` when strict synchronization / handoff confirmation between producer and consumer is required without extra condition variables.
