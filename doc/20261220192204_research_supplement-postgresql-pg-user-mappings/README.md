# Research Supplement: PostgreSQL `pg_user_mappings` System View

- **Track / Cells**: Track H (`H604-H606`)
- **Batch**: `21513-b456` (`code-producer-seat`)
- **Primary Source**: PostgreSQL Documentation, Section 53.38 `pg_user_mappings` ([PostgreSQL Docs](https://www.postgresql.org/docs/current/view-pg-user-mappings.html))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Relationship to `pg_user_mapping`

The `pg_user_mappings` system view provides publicly readable metadata about Foreign Data Wrapper (FDW) user mappings defined in a PostgreSQL database. It wraps the underlying `pg_user_mapping` system catalog (joined with `pg_foreign_server` and `pg_authid`) while enforcing row-level credential masking on the `umoptions` column so unprivileged roles cannot read stored remote passwords.

## 2. Column Schema

| Column      | Type     | Reference / Semantics                                                                 |
| :---------- | :------- | :------------------------------------------------------------------------------------ |
| `umid`      | `oid`    | References `pg_user_mapping.oid`; OID of the user mapping                             |
| `srvid`     | `oid`    | References `pg_foreign_server.oid`; OID of the foreign server containing this mapping |
| `srvname`   | `name`   | References `pg_foreign_server.srvname`; name of the foreign server                    |
| `umuser`    | `oid`    | References `pg_authid.oid`; OID of the mapped local role, or `0` for `PUBLIC`         |
| `usename`   | `name`   | Name of the local user being mapped (or `public` when `umuser = 0`)                   |
| `umoptions` | `text[]` | User-mapping-specific options as `keyword=value` strings, or `NULL` when masked       |

## 3. Credential Masking Rules and Security History

Because FDW user mappings routinely store remote credentials (such as `user` and `password` options for `postgres_fdw`), `pg_user_mappings.umoptions` evaluates to `NULL` **unless** at least one of the following holds:

1. The current user is the mapped user (`umuser`) **and** either owns the foreign server or holds `USAGE` privilege on that foreign server.
2. The current user is the foreign server owner and the mapping is for `PUBLIC`.
3. The current user is a superuser.

**Security note (CVE-2017-7547)**: Prior to PostgreSQL 9.6.4 (and corresponding minor releases), `pg_user_mappings` exposed `umoptions` to a mapped user even if that user lacked `USAGE` privilege on the foreign server, risking disclosure of passwords set by a server owner. The tightened rule aligns `pg_user_mappings` with `information_schema.user_mapping_options`.

## 4. Verification Checklist for Integrator Review

- Verify that `https://www.postgresql.org/docs/current/view-pg-user-mappings.html` resolves to the PostgreSQL `pg_user_mappings` documentation.
- Confirm all 6 columns (`umid`, `srvid`, `srvname`, `umuser`, `usename`, `umoptions`) and the three `umoptions` visibility conditions match the official documentation.
