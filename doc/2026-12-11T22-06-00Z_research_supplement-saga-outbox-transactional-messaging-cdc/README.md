# Research Supplement: Transactional Outbox, CDC Relays, and Saga Workflows (Track H: H43-H45)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track H (H43 dual-write anomalies and the Transactional Outbox pattern with atomic DB commits, H44 polling publishers vs. WAL/CDC tailing and at-least-once consumer deduplication, H45 compensating Saga workflows and dead-letter queue DLQ replay for federated/external integrations)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Whenever an ID node commits a local document update and also needs to notify an external webhook, search index, email/chat bridge, or federated peer, writing to the database and then calling the network outside the transaction creates a classic **dual-write** hazard: a crash in between leaves the two systems permanently out of sync.

1. How does the Transactional Outbox pattern guarantee atomic durability between local state changes and outbound events without two-phase commit (2PC)?
2. How do `FOR UPDATE SKIP LOCKED` polling relays compare against WAL/CDC tailers (like Debezium), and why must consumers still be idempotent?
3. How do Sagas and Dead-Letter Queues (DLQs) handle multi-step external failures that cannot be rolled back atomically?

## 2. Primary Source Findings

### 2.1 Dual-Write Anomalies and the Transactional Outbox (H43)

Writing to a local database and publishing to a message broker or webhook in two separate calls fails in both directions: if the process crashes after the DB commit, the event is lost forever; if the DB rolls back after the network call, downstream subscribers receive a phantom event.

The **Transactional Outbox** pattern writes the domain state mutation and an `outbox_events` row inside the **exact same ACID database transaction** (SQLite or Postgres), and a separate background relay delivers committed outbox rows asynchronously (see [Microservices.io: Transactional Outbox Pattern](https://microservices.io/patterns/data/transactional-outbox.html)).

### 2.2 Polling Relays vs. CDC and Consumer Deduplication (H44)

Two delivery mechanisms drain committed outbox rows:

- **SQL polling relay**: Periodically claims batches of pending rows (in Postgres via `SELECT ... FOR UPDATE SKIP LOCKED` to avoid worker contention; in single-writer SQLite via a monotonic sequence cursor) and marks them delivered (see [PostgreSQL SELECT Documentation (`FOR UPDATE SKIP LOCKED`)](https://www.postgresql.org/docs/current/sql-select.html)). Simple, zero external infrastructure, and ideal for self-hosted ID nodes.
- **Log-based CDC**: Tools like Debezium tail the database WAL directly and route outbox inserts to Kafka/NATS with millisecond latency and zero polling load on the primary tables (see [Debezium Outbox Event Router](https://debezium.io/documentation/reference/stable/transformations/outbox-event-router.html)).
- **At-least-once guarantee**: Because a relay can crash after delivering a webhook but before recording completion, outbox delivery is strictly **at-least-once**; every consumer must deduplicate using the immutable `event_id` (see [AWS Builders' Library: Making Retries Safe with Idempotent APIs](https://aws.amazon.com/builders-library/making-retries-safe-with-idempotent-APIs/)).

### 2.3 Sagas and Dead-Letter Queue (DLQ) Replay (H45)

Multi-step workflows spanning independent services or federated nodes cannot use distributed ACID locks. The **Saga pattern** breaks a workflow into local transactions paired with explicit **compensating actions** when a downstream step fails permanently (see [Microservices.io: Saga Pattern](https://microservices.io/patterns/data/saga.html)).

- **Poison pills and DLQs**: Exponential backoff with jitter handles transient outages; after `max_attempts` (e.g., 10 retries), move failing outbox entries into a persistent `dead_letter` state with the last error message so one broken webhook endpoint never stalls delivery to healthy subscribers, and provide a CLI/UI command to inspect and replay DLQ items once fixed.

## 3. Design Implications for ID

| Integration Pattern               | Recommended Default for ID                                                | Guardrail                                                             |
| :-------------------------------- | :------------------------------------------------------------------------ | :-------------------------------------------------------------------- |
| Local DB + webhook / index update | Write domain row + `outbox_events` row in one SQLite/Postgres transaction | Never fire external HTTP webhooks inside an open DB transaction       |
| Relay mechanism                   | Simple bounded-batch SQL polling relay + wake-up notification channel     | Avoid requiring Kafka/Debezium for self-hosted single-node installs   |
| Delivery semantics                | At-least-once with deterministic `event_id` (`UUIDv7` or ULID) header     | Document consumer deduplication requirements on every webhook payload |
| Failure isolation                 | Per-destination backoff + persistent DLQ table after `max_attempts`       | Never let one offline webhook block other destinations' outbox drain  |

## 4. Open Questions and Follow-Up Hooks

- Should ID unify outbound webhooks, async full-text re-indexing, and peer push notifications onto one shared `outbox_events` table with per-topic cursors?
- What retention window (e.g., 7 days for delivered events, 30 days for DLQ entries) keeps the outbox table bounded without losing debugging context?

## 5. Primary Sources

1. [Microservices.io: Transactional Outbox Pattern](https://microservices.io/patterns/data/transactional-outbox.html)
2. [Microservices.io: Saga Pattern](https://microservices.io/patterns/data/saga.html)
3. [Debezium Outbox Event Router Documentation](https://debezium.io/documentation/reference/stable/transformations/outbox-event-router.html)
4. [AWS Builders' Library: Making Retries Safe with Idempotent APIs](https://aws.amazon.com/builders-library/making-retries-safe-with-idempotent-APIs/)
5. [PostgreSQL `SELECT` Documentation (`FOR UPDATE SKIP LOCKED`)](https://www.postgresql.org/docs/current/sql-select.html)
   | Integration Pattern | Recommended Default for ID | Guardrail |
   | :--- | :--- | :--- |
   | Local DB + webhook / index update | Write domain row + `outbox_events` row in one SQLite/Postgres transaction | Never fire external HTTP webhooks inside an open DB transaction |
   | Relay mechanism | Simple bounded-batch SQL polling relay + wake-up notification channel | Avoid requiring Kafka/Debezium for self-hosted single-node installs |
   | Delivery semantics | At-least-once with deterministic `event_id` (`UUIDv7` or ULID) header | Document consumer deduplication requirements on every webhook payload |
   | Failure isolation | Per-destination backoff + persistent DLQ table after `max_attempts` | Never let one offline webhook block other destinations' outbox drain |
