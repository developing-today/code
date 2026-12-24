# Research Supplement: PostgreSQL `pg_collation` System Catalog

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track H (`H724-H726`)
- **Batch**: `21513-b546` (`offset-producer-seat`)
- **Primary Sources**:
  - PostgreSQL Documentation, Section 52.12 (`pg_collation`): https://www.postgresql.org/docs/current/catalog-pg-collation.html
  - PostgreSQL Documentation, Section 23.2 (_Collation Support_): https://www.postgresql.org/docs/current/collation.html

## 1. Catalog Role and Column Schema (H724)

The PostgreSQL system catalog **`pg_collation`** stores all available SQL collations -- schema objects that map SQL collation names to locale definitions supplied by collation providers (operating system `libc`, `icu`, `builtin`, or the database default). Uniqueness of a collation name (`collname`) is scoped per `(collnamespace, collencoding)`.

| Column                | Type   | Meaning & Invariant                                                                          |
| --------------------- | ------ | -------------------------------------------------------------------------------------------- |
| `collname`            | `name` | Collation name (unique per namespace and encoding)                                           |
| `collnamespace`       | `oid`  | References `pg_namespace.oid` (standard/predefined collations live in `pg_catalog`)          |
| `collowner`           | `oid`  | References `pg_authid.oid`                                                                   |
| `collprovider`        | `char` | Provider code: `d` = database default, `b` = `builtin`, `c` = `libc`, `i` = `icu`            |
| `collisdeterministic` | `bool` | Whether the collation is deterministic (equal strings must be byte-identical)                |
| `collencoding`        | `int4` | Applicable encoding ID, or `-1` if valid for any database encoding                           |
| `collcollate`         | `text` | `LC_COLLATE` value for `libc` provider; `NULL` when `collprovider != 'c'`                    |
| `collctype`           | `text` | `LC_CTYPE` value for `libc` provider; `NULL` when `collprovider != 'c'`                      |
| `colllocale`          | `text` | Provider locale name for non-`libc` providers; `NULL` when `collprovider = 'c'`              |
| `collicurules`        | `text` | Custom ICU collation rules for ICU collations                                                |
| `collversion`         | `text` | Provider-specific version recorded at creation and checked on use to detect sort-order drift |

## 2. Provider Semantics, Built-In Collations, and `initdb` Naming (H725)

- **Predefined & Built-In Collations**:
  - `default`: Selects the locale configured at database creation time.
  - `C` and `POSIX`: Traditional byte-order sorting treating only ASCII `A`-`Z` as letters; usable with any database encoding (`collencoding = -1`).
  - `pg_c_utf8`: Built-in UTF-8-only collation sorting by Unicode code point values, using Unicode simple case mapping for `lower`/`initcap`/`upper` and POSIX-compatible Unicode Compatibility Properties for pattern matching and regular expressions.
- **`libc` Collation Import and Stripped Names**:
  - During `initdb` (and later via `pg_import_system_collations()`), PostgreSQL imports OS locales from `libc` (e.g., `de_DE.utf8`) and also registers encoding-stripped aliases (e.g., `de_DE`).
  - Within any given database, PostgreSQL considers only `pg_collation` rows matching that database's encoding (plus `-1` encoding-independent rows); non-matching rows are ignored.
  - Predefined collations reside in `pg_catalog`, while user-defined collations created with `CREATE COLLATION` should reside in user schemas. Operators inspect active collations via `SELECT * FROM pg_collation` or `\dOS+` in `psql`.

## 3. Version Drift Protection and Strict Object Identity (H726)

- **Collation Version Drift (`collversion`)**:
  - When a collation object is created, PostgreSQL persists the provider's version string in `collversion` and compares it against the live provider version on use.
  - If an OS `glibc` or `ICU` upgrade changes sorting rules underneath existing B-tree indexes, the version mismatch alerts operators before silent index corruption or wrong query results accumulate.
- **Strict Collation Object Compatibility**:
  - PostgreSQL treats distinct collation objects as **incompatible even when their sorting behavior is identical**. For example, `SELECT a COLLATE "C" < b COLLATE "POSIX" FROM test1;` raises an error despite identical byte-order semantics.
  - Mixing encoding-stripped (`de_DE`) and encoding-qualified (`de_DE.utf8`) collation names in the same schema or query triggers the same incompatibility and is therefore discouraged.
- **Template Database Consideration**:
  - In `template0`, operators may manually create collations whose `collencoding` differs from `template0`'s own encoding so databases later cloned from `template0` with a different encoding inherit them.

## 4. Engineering Takeaways for Database and Migration Specs

- **Prefer Encoding-Independent or Built-In Collations Where Feasible**: Using `pg_c_utf8` or `C` avoids OS `libc` upgrade drift and eliminates reindexing surprises across container/OS upgrades.
- **Track `collversion` in Upgrade Runbooks**: Any PostgreSQL host OS or ICU upgrade procedure must audit `pg_collation.collversion` mismatches and schedule `REINDEX` + `ALTER COLLATION ... REFRESH VERSION`.
- **Standardize on One Collation Name Form**: Pick either stripped or explicit collation names consistently across DDL and queries so PostgreSQL's strict collation-object identity checks never fail on joins or comparisons.
