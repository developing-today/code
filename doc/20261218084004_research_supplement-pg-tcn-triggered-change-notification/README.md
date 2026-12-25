# PostgreSQL `tcn` -- Triggered Change Notification Extension

- **Track / Cells**: Track H (`H448`, `H449`, `H450`)
- **Primary Source**: PostgreSQL Documentation, _Appendix F: `tcn` -- a trigger function to notify listeners of changes to table content_: https://www.postgresql.org/docs/current/tcn.html

## Overview & Usage

The built-in contrib module **`tcn`** provides a C trigger function, **`triggered_change_notification()`**, that emits PostgreSQL asynchronous `NOTIFY` events whenever rows are inserted, updated, or deleted on a table with a primary key. Clients subscribed via `LISTEN` receive compact, parseable change notifications without polling.

### 1. Trigger Attachment & Channel Configuration

- Must be attached as an **`AFTER INSERT OR UPDATE OR DELETE ... FOR EACH ROW`** trigger:
  ```sql
  CREATE EXTENSION tcn;
  CREATE TRIGGER tcndata_tcn
    AFTER INSERT OR UPDATE OR DELETE ON tcndata
    FOR EACH ROW EXECUTE FUNCTION triggered_change_notification();
  ```
- **Channel name**: Defaults to `tcn`, or accepts a single optional string argument specifying a custom `NOTIFY` channel name.
- **Primary key requirement**: The target table must have a primary key because the notification payload identifies the affected row strictly by its primary key column(s).

### 2. Notification Payload Format

Each notification payload is a comma-separated ASCII-friendly string:

```text
"<table_name>",<op>,"<pk_col1>"='<val1>',"<pk_col2>"='<val2>'
```

- **Operation code `<op>`**: `I` (INSERT), `U` (UPDATE), or `D` (DELETE).
- **Quoting rules**: Table and column identifiers are always wrapped in double quotes (`"`), and primary key values are always wrapped in single quotes (`'`); embedded quotes are doubled for unambiguous regex/parser extraction.

### 3. Transactional Semantics & Operational Limits

- **Commit-bound delivery**: Because `tcn` relies on PostgreSQL `NOTIFY`, notifications are delivered **only if and when the modifying transaction commits** (rolled-back transactions emit nothing), and duplicate identical payloads within the same transaction are deduplicated by `NOTIFY`.
- **Payload size & throughput**: `NOTIFY` payloads are capped at 8,000 bytes and share the cluster-wide `pg_notify` SLRU queue. `tcn` is well-suited for lightweight cache invalidation and low-to-moderate event fan-out, whereas high-throughput durable CDC pipelines should use logical decoding (`pgoutput` / replication slots) instead.
- **Primary Source**: PostgreSQL Documentation, *Appendix F: `tcn` -- a trigger function to notify listeners of changes to table content*: https://www.postgresql.org/docs/current/tcn.html
