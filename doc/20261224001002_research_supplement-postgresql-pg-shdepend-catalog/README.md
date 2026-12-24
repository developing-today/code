# Research Supplement: PostgreSQL System Catalog -- `pg_shdepend`

- **Track / Cells**: Track H (`H802-H804`)
- **Batch**: `21513-b607` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - PostgreSQL Documentation, Section 52.48 (`pg_shdepend`): https://www.postgresql.org/docs/current/catalog-pg-shdepend.html

## 1. Purpose and Cluster-Wide Scope

The `pg_shdepend` system catalog records dependency relationships between database objects and **shared cluster objects** (specifically roles and tablespaces). Unlike `pg_depend` (which tracks intra-database dependencies), `pg_shdepend` is shared across all databases in a PostgreSQL cluster: there is only one copy per cluster.

In every case, an entry in `pg_shdepend` indicates that the referenced shared object cannot be dropped without also dropping (or reassigning/revoking) the dependent object.

## 2. Schema Definition

`pg_shdepend` defines seven columns (Table 52.48):

| Column       | Type   | Description                                                                                                               |
| :----------- | :----- | :------------------------------------------------------------------------------------------------------------------------ |
| `dbid`       | `oid`  | OID of the database (`pg_database.oid`) containing the dependent object, or `0` if the dependent object is itself shared. |
| `classid`    | `oid`  | OID of the system catalog (`pg_class.oid`) containing the dependent object.                                               |
| `objid`      | `oid`  | OID of the specific dependent object.                                                                                     |
| `objsubid`   | `int4` | Table column number when the dependency is on a specific column; `0` for all other object types.                          |
| `refclassid` | `oid`  | OID of the shared system catalog (`pg_class.oid`) containing the referenced object.                                       |
| `refobjid`   | `oid`  | OID of the referenced shared object.                                                                                      |
| `deptype`    | `char` | Single-character code classifying the dependency semantics.                                                               |

## 3. Dependency Types (`deptype`) and Pinned Objects

PostgreSQL defines five `deptype` values in `pg_shdepend`:

- **`o` (`SHARED_DEPENDENCY_OWNER`)**: The referenced role owns the dependent object.
- **`a` (`SHARED_DEPENDENCY_ACL`)**: The referenced role appears in the ACL of the dependent object (omitted for the object's owner, who already holds an `o` entry).
- **`i` (`SHARED_DEPENDENCY_INITACL`)**: The referenced role appears in a `pg_init_privs` entry for the dependent object.
- **`r` (`SHARED_DEPENDENCY_POLICY`)**: The referenced role is named as the target of a row-level security policy.
- **`t` (`SHARED_DEPENDENCY_TABLESPACE`)**: The referenced tablespace is assigned to a relation that does not itself have physical storage (for example, a partitioned table).

Objects created during `initdb` are considered **pinned**, and PostgreSQL omits `pg_shdepend` rows where either the dependent or referenced object is pinned.

## 4. Operational Diagnostics

When `DROP ROLE` or `DROP TABLESPACE` fails due to cross-database references, querying `pg_shdepend` filtered by `refobjid` immediately identifies every `dbid` where `REASSIGN OWNED BY` or `DROP OWNED BY` must be executed before the shared object can be cleanly removed.
