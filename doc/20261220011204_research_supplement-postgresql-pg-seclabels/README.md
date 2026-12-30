# Research Supplement: PostgreSQL 19 System View `pg_seclabels`

- **Batch / Cell**: `21513-b420` / Track H (`H556-H558`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [PostgreSQL 19 Documentation: Section 53.25 `pg_seclabels`](https://www.postgresql.org/docs/current/view-pg-seclabels.html)

## 1. Purpose and Relation to Underlying Catalogs

The `pg_seclabels` system view provides a human-readable, easier-to-query projection over the `pg_seclabel` catalog, which stores security labels attached to database objects via the SQL `SECURITY LABEL` command. While `pg_seclabel` stores raw OIDs (`objoid`, `classoid`, `objsubid`) and provider/label strings, `pg_seclabels` resolves each object's human-readable type (`objtype`), namespace (`objnamespace`), and name (`objname`). (Cluster-wide shared objects use `pg_shseclabel` instead.)

## 2. Schema Reference (Table 53.25)

| Column         | Type   | References             | Description                                                                                                                    |
| -------------- | ------ | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `objoid`       | `oid`  | Any OID column         | OID of the object this security label pertains to.                                                                             |
| `classoid`     | `oid`  | `pg_class.oid`         | OID of the system catalog this object appears in.                                                                              |
| `objsubid`     | `int4` | --                     | Column number for a security label on a table column (`objoid`/`classoid` refer to the table); `0` for all other object types. |
| `objtype`      | `text` | --                     | Type of object to which this label applies, as text.                                                                           |
| `objnamespace` | `oid`  | `pg_namespace.oid`     | OID of the namespace for this object, if applicable; otherwise `NULL`.                                                         |
| `objname`      | `text` | --                     | Name of the object to which this label applies, as text.                                                                       |
| `provider`     | `text` | `pg_seclabel.provider` | Label provider associated with this label (for example, `selinux` or `anon`).                                                  |
| `label`        | `text` | `pg_seclabel.label`    | Security label text applied to this object.                                                                                    |

## 3. Operational Use and Relevance to `developing-today/code`

Because `pg_seclabels` supports multiple independent `provider` namespaces on the same database object (including individual table columns via `objsubid > 0`), it enables declarative policy auditing (such as Mandatory Access Control or PII anonymization tagging) without mutating user table schemas. This pattern maps directly to metadata-driven access control and audit views in `developing-today/code`.

## 4. Verification Checklist for Integrator

- Verify the PostgreSQL documentation URL resolves and column definitions match Section 53.25.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
