# PostgreSQL System Catalog: `pg_ts_template`

- **Track / Cells**: Track H (`H790-H792`)
- **Batch**: `21513-b597` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [PostgreSQL Documentation -- pg_ts_template](https://www.postgresql.org/docs/current/catalog-pg-ts-template.html)

## 1. Role and Security Separation in Full-Text Search

`pg_ts_template` defines PostgreSQL full-text search **dictionary templates**. A template encapsulates the low-level C implementation of a class of text search dictionaries (such as `simple`, `snowball`, `ispell`, `synonym`, or `thesaurus`), whereas individual dictionaries in `pg_ts_dict` reference a template and supply high-level configuration options (such as stopword filenames or stemming language).

PostgreSQL separates `pg_ts_template` from `pg_ts_dict` deliberately as a **privilege boundary**:

- **Superuser-only template registration (`CREATE TEXT SEARCH TEMPLATE`)**: Because template callbacks accept `internal` C pointers, only superusers may create or alter templates in `pg_ts_template`.
- **Unprivileged dictionary instantiation (`CREATE TEXT SEARCH DICTIONARY`)**: Non-superuser database owners can safely instantiate and customize dictionaries backed by vetted templates without being able to invoke arbitrary C functions.

## 2. Catalog Schema

| Column          | Type      | Reference / Meaning                                              |
| :-------------- | :-------- | :--------------------------------------------------------------- |
| `oid`           | `oid`     | Row identifier                                                   |
| `tmplname`      | `name`    | Text search template name (unique within `tmplnamespace`)        |
| `tmplnamespace` | `oid`     | Namespace (`pg_namespace.oid`) containing the template           |
| `tmplinit`      | `regproc` | Optional initialization function (`pg_proc.oid`), or `0` if none |
| `tmpllexize`    | `regproc` | Required lexeme-normalization function (`pg_proc.oid`)           |

## 3. Callback Contract

1. **Initialization (`tmplinit(internal) -> internal`)**: Invoked once per backend when a dictionary based on this template is first loaded. Receives a `List *` of `DefElem` option pairs (from `pg_ts_dict.dictinitoption`), validates them, loads stopwords/stemmers into memory, and returns an opaque private state pointer.
2. **Lexizing (`tmpllexize(internal, internal, internal, internal) -> internal`)**: Invoked for every token routed to the dictionary via `pg_ts_config_map`. Receives `(dict_state, token_ptr, token_len, dict_substate)` and returns:
   - `NULL` if the dictionary does not recognize the token (passing it to the next dictionary in the configuration mapping);
   - An empty `TSLexeme` array if the token is recognized as a stopword (discarded);
   - One or more normalized `TSLexeme` entries (for example, stemmed roots or synonym expansions).

## 4. Built-in Templates and Inspection

PostgreSQL ships with five built-in templates in `pg_catalog`: `simple`, `synonym`, `ispell`, `thesaurus`, and `snowball`. Inspect installed templates and dependent dictionaries via:

```sql
SELECT t.tmplname, n.nspname, t.tmplinit, t.tmpllexize, count(d.oid) AS dict_count
FROM pg_ts_template t
JOIN pg_namespace n ON n.oid = t.tmplnamespace
LEFT JOIN pg_ts_dict d ON d.dicttemplate = t.oid
GROUP BY t.oid, t.tmplname, n.nspname, t.tmplinit, t.tmpllexize
ORDER BY n.nspname, t.tmplname;
```

## 5. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary PostgreSQL documentation URL resolves (`https://www.postgresql.org/docs/current/catalog-pg-ts-template.html`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
