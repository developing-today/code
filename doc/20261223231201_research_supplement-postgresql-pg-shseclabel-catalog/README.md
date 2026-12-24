# Research Supplement: PostgreSQL System Catalog -- `pg_shseclabel`

- **Track / Cells**: Track H (`H799-H801`)
- **Batch**: `21513-b605` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - PostgreSQL Documentation, Section 52.50 (`pg_shseclabel`): https://www.postgresql.org/docs/current/catalog-pg-shseclabel.html

## 1. Purpose and Cluster-Wide Scope

The `pg_shseclabel` system catalog stores security labels attached to **shared database objects** (such as databases, roles, and tablespaces). Security labels are created, modified, or removed via the `SECURITY LABEL` SQL command, typically in conjunction with mandatory access control (MAC) or labeling extensions (such as `sepgsql` or custom label providers).

Unlike most PostgreSQL system catalogs, `pg_shseclabel` is shared across all databases in a cluster: there is exactly one copy of `pg_shseclabel` per cluster rather than one per database. Its per-database counterpart is `pg_seclabel`, which stores security labels for objects scoped to a single database.

## 2. Schema Definition

`pg_shseclabel` defines four columns (Table 52.50):

| Column     | Type   | Description                                                                                                   |
| :--------- | :----- | :------------------------------------------------------------------------------------------------------------ |
| `objoid`   | `oid`  | OID of the shared object this security label pertains to (references the relevant shared catalog OID column). |
| `classoid` | `oid`  | OID of the system catalog (`pg_class.oid`) in which the labeled object appears.                               |
| `provider` | `text` | Name of the security label provider associated with this label.                                               |
| `label`    | `text` | Security label text applied to the object.                                                                    |

Notice that unlike `pg_seclabel`, `pg_shseclabel` does not include an `objsubid` column because shared cluster objects (databases, roles, tablespaces) do not have sub-object column identifiers.

## 3. Operational and Migration Considerations

- **Human-readable inspection**: PostgreSQL provides the `pg_shseclabels` system view (Section 53.25) as a convenience wrapper over `pg_shseclabel` that resolves `objoid` and `classoid` into object types and names.
- **Logical dumps and cluster upgrades**: Because `pg_shseclabel` is cluster-wide, single-database `pg_dump` runs do not capture shared security labels on roles or tablespaces; cluster-level `pg_dumpall` (or explicit label-provider reconciliation) is required to preserve shared labels across cluster migrations.
- **Multiple providers**: The `(objoid, classoid, provider)` tuple allows distinct security label providers to attach independent labels to the same shared object without overwriting each other.
