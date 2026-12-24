# PostgreSQL `pg_ts_config` System Catalog Research Supplement

- Story: `developing-today/code#21513` (Track H, cells `H778-H780`; parent `#18437`, epic `#20785`)
- Primary Source: PostgreSQL Documentation, System Catalog `pg_ts_config` (`https://www.postgresql.org/docs/current/catalog-pg-ts-config.html`)
- Supporting References: `pg_ts_config_map` (`https://www.postgresql.org/docs/current/catalog-pg-ts-config-map.html`), `pg_ts_parser` (`https://www.postgresql.org/docs/current/catalog-pg-ts-parser.html`), Full Text Search Configuration (`https://www.postgresql.org/docs/current/textsearch-configuration.html`)

## 1. Catalog Role

`pg_catalog.pg_ts_config` stores the top-level definitions of PostgreSQL full-text search (FTS) configurations. A text search configuration binds a single **text search parser** (`pg_ts_parser`) to an ordered set of **token-type-to-dictionary mappings** stored in the companion catalog `pg_ts_config_map`.

Whenever `to_tsvector(regconfig, text)` or `to_tsquery(regconfig, text)` executes, PostgreSQL resolves the `regconfig` OID in `pg_ts_config`, invokes `cfgparser` to segment input text into typed tokens (e.g., `asciiword`, `numword`, `url`, `email`), and routes each token type through the dictionary chain defined in `pg_ts_config_map` until a dictionary recognizes or drops the token.

## 2. Schema and Column Semantics

| Column         | Type   | References         | Description                                    |
| -------------- | ------ | ------------------ | ---------------------------------------------- |
| `oid`          | `oid`  | --                 | Row identifier (`regconfig` OID)               |
| `cfgname`      | `name` | --                 | Configuration name (unique per `cfgnamespace`) |
| `cfgnamespace` | `oid`  | `pg_namespace.oid` | Schema containing the configuration            |
| `cfgowner`     | `oid`  | `pg_authid.oid`    | Owning role permitted to `ALTER`/`DROP`        |
| `cfgparser`    | `oid`  | `pg_ts_parser.oid` | Parser OID used to tokenize raw text           |

Unique index invariants:

- `pg_ts_config_oid_index` on `(oid)`
- `pg_ts_config_cfgname_index` on `(cfgname, cfgnamespace)`

## 3. Relationship with `pg_ts_config_map` and `default_text_search_config`

`pg_ts_config` itself contains no token mappings; all per-token dictionary stacks live in `pg_ts_config_map`:

- `mapcfg` (`oid` -> `pg_ts_config.oid`): owning configuration.
- `maptokentype` (`int4`): numeric token type ID produced by `cfgparser`.
- `mapseqno` (`int4`): 1-based evaluation order within a `(mapcfg, maptokentype)` group.
- `mapdict` (`oid` -> `pg_ts_dict.oid`): dictionary consulted at step `mapseqno`.

Key operational rule for `to_tsvector` and expression indexes:

- The 1-argument `to_tsvector(text)` overload reads the session GUC `default_text_search_config`, making it `STABLE` rather than `IMMUTABLE`. Consequently, PostgreSQL rejects `CREATE INDEX ... USING gin (to_tsvector(body))`.
- Passing an explicit `regconfig` (e.g., `to_tsvector('pg_catalog.english', body)`) invokes the 2-argument `IMMUTABLE` overload bound to a concrete `pg_ts_config.oid`, allowing GIN/GiST index creation.
- **Caveat on Mutability**: Even with an explicit `regconfig`, running `ALTER TEXT SEARCH CONFIGURATION ... ALTER MAPPING` mutates `pg_ts_config_map` without automatically reindexing existing GIN/GiST expression indexes. Any dictionary or stop-word change requires a `REINDEX` to restore search consistency.

## 4. Diagnostic Introspection Query

```sql
SELECT
    n.nspname AS schema_name,
    c.cfgname AS config_name,
    p.prsname AS parser_name,
    count(m.mapdict) AS mapping_entries
FROM pg_catalog.pg_ts_config c
JOIN pg_catalog.pg_namespace n ON n.oid = c.cfgnamespace
JOIN pg_catalog.pg_ts_parser p ON p.oid = c.cfgparser
LEFT JOIN pg_catalog.pg_ts_config_map m ON m.mapcfg = c.oid
GROUP BY n.nspname, c.cfgname, p.prsname
ORDER BY n.nspname, c.cfgname;
```

## 5. Relevance to `developing-today/code`

For PostgreSQL-backed search indexes in `id`/`atlas` services: (1) always pin an explicit schema-qualified `regconfig` (`'pg_catalog.english'` or `'pg_catalog.simple'`) in DDL and queries to avoid `search_path` and `default_text_search_config` drift, and (2) treat `ALTER TEXT SEARCH CONFIGURATION` migrations as requiring an explicit concurrent `REINDEX` rollout step.
