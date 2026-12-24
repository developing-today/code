# Research Supplement: PostgreSQL -- `pg_wait_events` System View

- **Batch / Seat**: `21513-b454` (`code-producer-seat`)
- **Cells**: `H601-H603` (Track H -- PostgreSQL System Views)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [PostgreSQL Documentation: 53.40. pg_wait_events](https://www.postgresql.org/docs/current/view-pg-wait-events.html)

## 1. Purpose & Self-Describing Wait Diagnostics

`pg_wait_events` is a read-only system view that exposes the catalog of wait event types, wait event names, and human-readable descriptions supported by the running PostgreSQL server instance.

- Rather than hardcoding version-specific wait event tables inside external monitoring agents, operators can join `pg_stat_activity` (`wait_event_type`, `wait_event`) directly against `pg_wait_events` (`type`, `name`) to obtain exact, version-matched diagnostic descriptions.

## 2. Schema Definition

| Column        | Type   | Description                                                      |
| ------------- | ------ | ---------------------------------------------------------------- |
| `type`        | `text` | Wait event type (e.g., `LWLock`, `Lock`, `IO`, `IPC`, `Client`). |
| `name`        | `text` | Specific wait event name within the type.                        |
| `description` | `text` | Human-readable explanation of what the backend is waiting on.    |

## 3. Engineering Takeaways for `developing-today/code`

- Expose **self-describing diagnostic registries** (pairing machine keys `type` + `name` with server-owned `description` text) so monitoring UIs and CLI inspectors stay accurate across version upgrades without duplicating enum tables.
