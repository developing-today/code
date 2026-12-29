# PostgreSQL System Catalog: `pg_ts_parser`

- **Track / Cells**: Track H (`H787-H789`)
- **Batch**: `21513-b595` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [PostgreSQL Documentation -- pg_ts_parser](https://www.postgresql.org/docs/current/catalog-pg-ts-parser.html)

## 1. Role in Full-Text Search Architecture

`pg_ts_parser` stores definitions of PostgreSQL full-text search (FTS) parsers. A text search parser is responsible for splitting raw document text into typed tokens (such as ASCII words, email addresses, URLs, hostnames, integers, and whitespace) before those tokens are routed through `pg_ts_config_map` to dictionaries registered in `pg_ts_dict`.

Because text search parsers operate directly on internal PostgreSQL memory structures (`internal` pseudo-type arguments and C pointers), parser callback functions must be implemented in C and registered by a superuser via `CREATE TEXT SEARCH PARSER`.

## 2. Catalog Schema

| Column         | Type      | Reference / Meaning                                                                               |
| :------------- | :-------- | :------------------------------------------------------------------------------------------------ |
| `oid`          | `oid`     | Row identifier                                                                                    |
| `prsname`      | `name`    | Text search parser name (unique within `prsnamespace`)                                            |
| `prsnamespace` | `oid`     | Namespace (`pg_namespace.oid`) containing the parser                                              |
| `prsstart`     | `regproc` | Startup function (`pg_proc.oid`) initializing parser state on an input string                     |
| `prstoken`     | `regproc` | Next-token extraction function (`pg_proc.oid`) returning `(token_type, token_ptr, token_len)`     |
| `prsend`       | `regproc` | Teardown/cleanup function (`pg_proc.oid`) freeing parser state                                    |
| `prsheadline`  | `regproc` | Headline generation function (`pg_proc.oid`) used by `ts_headline()`, or `0` if unsupported       |
| `prslextype`   | `regproc` | Lexeme/token-type enumeration function (`pg_proc.oid`) returning supported token type descriptors |

## 3. Callback Lifecycle and Execution Contract

When `to_tsvector()` or `ts_debug()` invokes a text search configuration (`pg_ts_config.cfgparser -> pg_ts_parser.oid`), PostgreSQL executes the parser callbacks in strict sequence:

1. **Initialization (`prsstart(internal, integer) -> internal`)**: Receives a pointer to the document buffer and its byte length, allocates parser working state in the active memory context, and returns an opaque state pointer.
2. **Token streaming (`prstoken(internal, internal, internal) -> internal`)**: Called repeatedly with the state pointer and output slots for token pointer and length; returns a positive integer token type code (matching an ID from `prslextype`) or `0` at end-of-input.
3. **Teardown (`prsend(internal) -> void`)**: Releases any external resources held by the parser state (also invoked on normal completion).
4. **Type introspection (`prslextype(internal) -> internal`)**: Returns an array of `LexDescr` structs mapping integer token type IDs to short aliases and human-readable descriptions (exposed via `ts_token_type(parser_name)`).
5. **Snippet highlighting (`prsheadline(internal, internal, tsquery) -> internal`)**: Optional callback invoked by `ts_headline()` to mark matching token spans with start/stop delimiters.

## 4. Operational Notes and Catalog Inspection

- **Default parser**: PostgreSQL ships with `pg_catalog.default`, which recognizes 23 built-in token classes (words, URLs, file paths, emails, floats, version strings, XML tags, etc.).
- **Schema-qualified uniqueness**: `(prsname, prsnamespace)` has a unique index; dropping a parser requires `CASCADE` if any `pg_ts_config` entry references its `oid`.
- **Diagnostic query**: Inspect registered parsers and their callback signatures via `SELECT p.prsname, n.nspname, p.prsstart, p.prstoken, p.prsend, p.prsheadline, p.prslextype FROM pg_ts_parser p JOIN pg_namespace n ON n.oid = p.prsnamespace;`.

## 5. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary PostgreSQL documentation URL resolves (`https://www.postgresql.org/docs/current/catalog-pg-ts-parser.html`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
