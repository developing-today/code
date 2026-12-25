# Research Supplement: PostgreSQL System Catalog -- `pg_language`

- **Batch**: `21513-b576` (`offset-producer-seat`)
- **Track / Items**: Track H (`H763-H765`)
- **Primary Source**:
  - PostgreSQL Documentation, Section 52.29: `pg_language` -- https://www.postgresql.org/docs/current/catalog-pg-language.html
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Purpose of `pg_language`

The PostgreSQL system catalog `pg_language` registers the languages in which functions and stored procedures can be written (managed via `CREATE LANGUAGE` and joined from `pg_proc.prolang` to `pg_language.oid`). It captures both built-in internal languages (such as `sql` and `internal`) and user-defined procedural languages (such as PL/pgSQL or extension-provided runtimes).

## 2. Core Columns and Foreign-Key Relationships

- **`lanname` / `lanowner` (`oid`, references `pg_authid.oid`)**: Name and owning role of the registered language.
- **`lanispl` (`bool`)**: `false` for internal languages (e.g., `sql`), `true` for user-defined procedural languages. PostgreSQL notes that `pg_dump` currently relies on `lanispl` to determine which languages must be emitted during dumps (though future releases may replace that mechanism).
- **`lanpltrusted` (`bool`)**: Security-boundary indicator. When `true`, the language is trusted -- meaning it is believed not to grant access to anything outside the normal SQL execution environment. When `false` (untrusted), **only superusers** can create functions in that language.
- **`lanplcallfoid` (`oid`, references `pg_proc.oid`)**: For non-internal languages, OID of the language handler function responsible for executing functions written in that language (`0` for internal languages).
- **`laninline` (`oid`, references `pg_proc.oid`)**: OID of the inline handler function responsible for executing anonymous `DO` code blocks (`0` if inline `DO` blocks are unsupported).
- **`lanvalidator` (`oid`, references `pg_proc.oid`)**: OID of the optional validator function invoked at `CREATE FUNCTION` time to verify syntax and semantic validity (`0` if no validator is registered).
- **`lanacl` (`aclitem[]`)**: Access privileges controlling `USAGE` grants on the language.

## 3. Security and Schema-Migration Takeaways

1. **Privilege-Escalation Guardrail**: Auditing `pg_language` rows with `lanpltrusted = false` (or unexpected `lanacl` `USAGE` grants on trusted languages) provides a crisp surface check for multi-tenant database security specs.
2. **Dump & Restore Determinism**: Because `pg_dump` keys language emission on `lanispl`, schema-diff tools should treat `lanispl = true` entries as migration-managed dependencies alongside extension ownership.
3. **Compile-Time Validation Hooks**: Checking `lanvalidator <> 0` distinguishes languages that perform eager `CREATE FUNCTION` syntax checks from those that defer errors until runtime invocation.
