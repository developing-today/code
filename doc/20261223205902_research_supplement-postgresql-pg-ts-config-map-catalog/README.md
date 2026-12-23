# PostgreSQL System Catalog: `pg_ts_config_map`

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track H (`H793-H795`)
- **Batch**: `21513-b600` (`offset-producer-seat`)

## 1. Catalog Role

Introduced in PostgreSQL 8.3, `pg_ts_config_map` defines the ordered pipeline of text search dictionaries consulted for each token type emitted by a text search configuration's parser. While `pg_ts_config` binds a configuration name to a single parser (`cfgparser`), `pg_ts_config_map` supplies the many-to-many ordered mapping from `(configuration, token_type)` to one or more dictionaries in `pg_ts_dict`.

## 2. Schema Definition & Column Semantics

| Column         | Type   | Reference            | Semantics                                                                              |
| -------------- | ------ | -------------------- | -------------------------------------------------------------------------------------- |
| `mapcfg`       | `oid`  | `pg_ts_config.oid`   | OID of the owning text search configuration.                                           |
| `maptokentype` | `int4` | Parser token type ID | Numeric token type emitted by the configuration's text search parser.                  |
| `mapseqno`     | `int4` | Ordering key         | Consultation priority for the dictionary; lower `mapseqno` values are evaluated first. |
| `mapdict`      | `oid`  | `pg_ts_dict.oid`     | OID of the text search dictionary consulted at this position in the chain.             |

## 3. Resolution & Operational Invariants

1. **Sequential Short-Circuiting**: For a given `(mapcfg, maptokentype)`, PostgreSQL iterates rows in ascending `mapseqno` order until a dictionary recognizes the token (returning either normalized lexemes or an empty stop-word array) or the list is exhausted (discarding the token).
2. **Unmapped Token Types**: Any parser token type with no rows in `pg_ts_config_map` for a given `mapcfg` is ignored during `to_tsvector` and `to_tsquery` tokenization.
3. **DDL Coupling**: `ALTER TEXT SEARCH CONFIGURATION ... ADD MAPPING / ALTER MAPPING / DROP MAPPING` mutates `pg_ts_config_map` rows directly; changing mappings invalidates semantic equivalence with previously indexed `tsvector` columns until reindexed.

## 4. Primary References

- PostgreSQL Documentation (Section 52.60 `pg_ts_config_map`): https://www.postgresql.org/docs/current/catalog-pg-ts-config-map.html
- pgPedia `pg_ts_config_map` Reference: https://pgpedia.info/p/pg_ts_config_map.html
