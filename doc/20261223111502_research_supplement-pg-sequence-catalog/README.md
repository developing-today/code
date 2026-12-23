# PostgreSQL System Catalog: `pg_sequence`

- **Track**: Track H (`H769-H771`)
- **Batch**: `21513-b581` (`code-producer-seat`)
- **Primary Sources**:
  - PostgreSQL Documentation: _52.47. `pg_sequence`_ (`https://www.postgresql.org/docs/current/catalog-pg-sequence.html`)
  - pgPedia: _`pg_sequence`_ (`https://pgpedia.info/p/pg_sequence.html`)

## 1. Purpose and Relation to `pg_class`

Introduced in PostgreSQL 10, the `pg_sequence` system catalog stores the configuration metadata for sequence relations (`CREATE SEQUENCE`, `SERIAL`/`IDENTITY` backing sequences). It complements `pg_class`, which holds the sequence's relation name, schema (`relnamespace`), owner, and ACLs (`relkind = 'S'`). Dynamic runtime state (current last value and `is_called` flag) is stored in the sequence relation itself rather than in `pg_sequence`.

## 2. Column Schema

| Column         | Type   | References     | Description                                                                                  |
| :------------- | :----- | :------------- | :------------------------------------------------------------------------------------------- |
| `seqrelid`     | `oid`  | `pg_class.oid` | OID of the `pg_class` entry for this sequence.                                               |
| `seqtypid`     | `oid`  | `pg_type.oid`  | Data type of the sequence (e.g., `int2`, `int4`, `int8`).                                    |
| `seqstart`     | `int8` | --             | Start value of the sequence.                                                                 |
| `seqincrement` | `int8` | --             | Increment step of the sequence (positive for ascending, negative for descending).            |
| `seqmax`       | `int8` | --             | Maximum value of the sequence.                                                               |
| `seqmin`       | `int8` | --             | Minimum value of the sequence.                                                               |
| `seqcache`     | `int8` | --             | Number of sequence values preallocated in session memory (`CACHE`).                          |
| `seqcycle`     | `bool` | --             | Whether the sequence wraps around upon reaching `seqmax` or `seqmin` (`CYCLE` / `NO CYCLE`). |

## 3. Diagnostic Queries and Spec-Gen Invariants

- **Lookup by Sequence Name**: Join `pg_sequence.seqrelid` to `pg_class.oid` (or filter via `WHERE seqrelid = 'my_seq'::regclass`) to inspect configured bounds and increment behavior without reading the sequence relation's current counter.
- **Exhaustion Audits**: Compare `seqtypid` (`int2` / `int4` / `int8` limits) and `seqmax`/`seqmin` with `seqcycle = false` to detect sequences at risk of integer wraparound or exhaustion before inserts fail.
- **Replica and Caching Semantics**: Note that `seqcache > 1` preallocates blocks per backend session, producing non-contiguous gaps across concurrent sessions or crashes without modifying `pg_sequence`.
