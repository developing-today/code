# PostgreSQL System Catalog: `pg_default_acl`

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b553` / Track H (`H733-H735`)
- **Primary Source**:
  - [PostgreSQL Documentation -- Section 52.17: `pg_default_acl`](https://www.postgresql.org/docs/current/catalog-pg-default-acl.html)

## 1. Purpose and Scope

`pg_catalog.pg_default_acl` stores initial access privileges configured via `ALTER DEFAULT PRIVILEGES` to be automatically assigned to **newly created objects** in a PostgreSQL database. Entries are scoped by owning role (`pg_authid`), optional schema (`pg_namespace`), and object type (`defaclobjtype`).

## 2. Key Columns and `defaclobjtype` Codes

Per PostgreSQL documentation (`catalog-pg-default-acl.html`):

- **`defaclobjtype` (`char`)**: Identifies the class of newly created object to which the default ACL applies:
  - `r`: relation (table, view)
  - `S`: sequence
  - `f`: function
  - `T`: type
  - `n`: schema
  - `L`: large object
- **`defaclacl` (`aclitem[]`)**: Array of access privileges to assign to matching objects upon creation.

## 3. Creation-Time Semantics and `NULL` ACL Pitfall

A critical invariant documented in PostgreSQL's `pg_default_acl` reference:

- **Consulted Only at Creation Time**: PostgreSQL reads `pg_default_acl` strictly when a new object is created. Running `ALTER DEFAULT PRIVILEGES` never retroactively updates permissions on already-existing tables, views, sequences, functions, types, schemas, or large objects.
- **Meaning of `NULL` in Other Catalogs**: When an ACL column (such as `pg_class.relacl`) in another system catalog is `NULL`, PostgreSQL interprets it as the **hard-wired built-in default privileges** for that object class -- **not** whatever entry currently exists in `pg_default_acl`.
- **Auditing Implication**: Schema-migration and RBAC audit tools must inspect both existing object ACLs (`pg_class`, `pg_proc`, etc.) and `pg_default_acl` (joined against `pg_authid` and `pg_namespace`) to verify both current access and future DDL behavior.
