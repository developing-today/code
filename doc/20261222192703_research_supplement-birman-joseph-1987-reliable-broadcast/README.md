# Birman and Joseph (1987): Reliable Communication in the Presence of Failures (`ABCAST`, `CBCAST`, `GBCAST`)

- **Batch**: `21513-b549` (`code-producer-seat`, Track A: `A730-A732`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Sources

This supplement captures the fault model and three ordered group-broadcast primitives introduced by Kenneth P. Birman and Thomas A. Joseph for the ISIS distributed system, grounded in:

1. K. P. Birman and T. A. Joseph, _Reliable Communication in the Presence of Failures_, ACM Transactions on Computer Systems (TOCS), Vol. 5, No. 1, pp. 47-76, February 1987 (`https://www.cs.purdue.edu/homes/bb/cs542-15Spr/Birman-Reliable-Broadcast.pdf`, DBLP: `https://dblp.org/rec/journals/tocs/BirmanJ87`).
2. K. P. Birman and T. A. Joseph, _On Communication Support for Fault Tolerant Process Groups_, IETF RFC 992, November 1986 (`https://www.rfc-editor.org/info/rfc992/`).

## Fault Model and Design Premise

- **Halting (fail-stop) failures**: The paper targets halting failures in which a process stops executing without performing incorrect actions.
- **Failure agreement over unilateral timeouts**: Because timeout-based failure detection cannot distinguish true process crashes from transient message loss, processes do not act unilaterally on local timeouts. Instead, a protocol agrees on failure events and orders them consistently with respect to other distributed events.
- **All-or-nothing atomicity**: Reliable broadcast ensures that if any destination delivers a message, then unless it fails, every destination in the group delivers it.

## The Three Broadcast Primitives

Birman and Joseph formalize fault-tolerant process group communication via three primitives with progressively stronger ordering guarantees:

| Primitive | Name             | Ordering and Synchronization Semantics                                                                                                                                                                                                                                                   |
| --------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CBCAST`  | Causal Broadcast | `CBCAST(msg, clabel, dests)` delivers atomically with minimal latency, enforcing partial-order causal delivery: if broadcast `B` precedes `B'` (via transitive closure of same-process send order and causal dependency), `B` is delivered before `B'` at every overlapping destination. |
| `ABCAST`  | Atomic Broadcast | Provides total-order atomic delivery across overlapping destinations so all recipients observe `ABCAST` messages in the same global order.                                                                                                                                               |
| `GBCAST`  | Group Broadcast  | Synchronizes group membership changes (failures, recoveries, joins) and state checkpoints, totally ordering group view updates relative to both `ABCAST` and `CBCAST` deliveries.                                                                                                        |

## Practical Significance

- Subsuming event ordering and failure notification into the communication substrate simplifies replication, state transfer, and checkpointing (for example, issuing a `GBCAST` to the group membership so all members observe a consistent logical state point for checkpointing or recovery).
- Separating lightweight causal ordering (`CBCAST`) from full total ordering (`ABCAST`) and membership synchronization (`GBCAST`) laid the foundation for the virtual synchrony model in fault-tolerant distributed systems.
