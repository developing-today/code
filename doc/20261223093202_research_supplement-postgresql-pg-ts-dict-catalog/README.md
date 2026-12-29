# PostgreSQL `pg_ts_dict` System Catalog Research Supplement

- Story: `developing-today/code#21513` (Track H, cells `H781-H783`; parent `#18437`, epic `#20785`)
- Primary Source: PostgreSQL Documentation, System Catalog `pg_ts_dict` (`https://www.postgresql.org/docs/current/catalog-pg-ts-dict.html`)
- Supporting References: `pg_ts_template` (`https://www.postgresql.org/docs/current/catalog-pg-ts-template.html`), Full Text Search Dictionaries (`https://www.postgresql.org/docs/current/textsearch-dictionaries.html`)

## 1. Catalog Role

`pg_catalog.pg_ts_dict` defines PostgreSQL full-text search **dictionaries**. A dictionary is a parameterized instantiation of a C-level **text search template** (`pg_ts_template`, such as `simple`, `snowball`, `ispell`, `synonym`, or `thesaurus`) paired with dictionary-specific initialization options (`dictinitoption`, such as `Language = 'english', StopWords = 'english'`).

Separating `pg_ts_dict` from `pg_ts_template` enforces a security boundary: only superusers can register C-function templates in `pg_ts_template`, whereas unprivileged database owners can safely instantiate and tune dictionaries in `pg_ts_dict` using `CREATE TEXT SEARCH DICTIONARY` without executing arbitrary C code.

## 2. Schema and Column Semantics

| Column           | Type   | References           | Description                                                       |
| ---------------- | ------ | -------------------- | ----------------------------------------------------------------- |
| `oid`            | `oid`  | --                   | Row identifier (`regdictionary` OID)                              |
| `dictname`       | `name` | --                   | Dictionary name (unique within `dictnamespace`)                   |
| `dictnamespace`  | `oid`  | `pg_namespace.oid`   | Schema containing the dictionary                                  |
| `dictowner`      | `oid`  | `pg_authid.oid`      | Owning role permitted to `ALTER`/`DROP`                           |
| `dicttemplate`   | `oid`  | `pg_ts_template.oid` | Underlying template supplying `tmplinit` and `tmpllexize`         |
| `dictinitoption` | `text` | --                   | Comma-separated key/value init option string passed to `tmplinit` |

Unique index invariants:

- `pg_ts_dict_oid_index` on `(oid)`
- `pg_ts_dict_dictname_index` on `(dictname, dictnamespace)`

## 3. Dictionary `lexize` Pipeline Semantics

When `pg_ts_config_map` routes a parser token through an ordered stack of dictionaries from `pg_ts_dict`, each dictionary's `tmpllexize` function returns one of three distinct outcomes:

1. **Non-Empty Array of Lexemes** (`{lex1, ...}`): Token recognized and normalized (e.g., Snowball stems `"running"` -> `{"run"}`); pipeline stops for this token unless marked as a filtering dictionary (`TSL_FILTER`).
2. **Empty Array** (`{}`): Token recognized as a **stop word**; discarded immediately and **not** passed to subsequent dictionaries in the stack.
3. **`NULL` (Unrecognized)**: Dictionary does not know the token; PostgreSQL passes the original token to the next dictionary in `pg_ts_config_map` (`mapseqno + 1`).

A classic ordering bug occurs when placing a catch-all dictionary like `simple` _before_ a stemmer (`english_stem`): because `simple` recognizes every non-stop-word token, the stemmer is never reached.

## 4. Introspection & Testing

Inspect dictionaries and their underlying templates:

```sql
SELECT
    n.nspname AS schema_name,
    d.dictname,
    t.tmplname AS template_name,
    d.dictinitoption
FROM pg_catalog.pg_ts_dict d
JOIN pg_catalog.pg_namespace n ON n.oid = d.dictnamespace
JOIN pg_catalog.pg_ts_template t ON t.oid = d.dicttemplate
ORDER BY n.nspname, d.dictname;
```

Test a single dictionary directly without modifying a configuration:

```sql
SELECT ts_lexize('pg_catalog.english_stem', 'databases');
```

## 5. Operational Caveats and Relevance to `developing-today/code`

1. **External File Dependencies**: Dictionaries using `StopWords`, `Synonyms`, or `DictFile` read files from `$SHAREDIR/tsearch_data` on every primary and standby server. In containerized or replicated `id`/`atlas` PostgreSQL deployments, custom `.stop`/`.syn` files must be baked into the server image across all replicas so physical/logical replication and index builds remain deterministic.
2. **Reindex After `ALTER TEXT SEARCH DICTIONARY`**: Changing `dictinitoption` (e.g., updating stop words) invalidates cached dictionary state on new sessions but does **not** rebuild existing `tsvector` GIN/GiST indexes; schedule a `REINDEX INDEX CONCURRENTLY` after dictionary changes.
