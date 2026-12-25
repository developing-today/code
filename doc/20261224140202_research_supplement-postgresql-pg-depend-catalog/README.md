# Research Supplement: PostgreSQL `pg_depend` System Catalog

- **Track / Cells**: Track H (`H838-H840`)
- **Batch**: `21513-b635` (`code-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://www.postgresql.org/docs/current/catalog-pg-depend.html
- **Related Cluster-Shared Catalog**: https://www.postgresql.org/docs/current/catalog-pg-shdepend.html

## Overview

The PostgreSQL system catalog `pg_depend` (Section 52.18) records dependency relationships between database-local objects so `DROP` commands can determine which dependent objects must be removed under `DROP CASCADE` or block removal under `DROP RESTRICT`. Cluster-wide shared object dependencies (such as roles and tablespaces) are tracked separately in `pg_shdepend`.

## Catalog Columns

- `classid` (`oid`, references `pg_class.oid`): OID of the system catalog containing the dependent object.
- `objid` (`oid`): OID of the specific dependent object.
- `objsubid` (`int4`): Column number for table column dependencies (`objid`/`classid` identify the table); `0` for all other object types.
- `refclassid` (`oid`, references `pg_class.oid`): OID of the system catalog containing the referenced object.
- `refobjid` (`oid`): OID of the specific referenced object.
- `refobjsubid` (`int4`): Column number when the referenced object is a table column; `0` otherwise.
- `deptype` (`char`): Code specifying the dependency subflavor.

## Dependency Flavors and Pinned Objects

- `DEPENDENCY_NORMAL` (`n`): Normal link between separately created objects (for example, a table column depending on its data type). The dependent object can be dropped independently, while dropping the referenced object requires `CASCADE`.
- `DEPENDENCY_AUTO` (`a`): Dependent object is dropped automatically when the referenced object is dropped, and can also be dropped separately.
- `DEPENDENCY_INTERNAL` (`i`): Internal implementation object (such as a view's `ON SELECT` rule) that cannot be dropped directly while its owning object exists.
- `DEPENDENCY_PARTITION_PRI` (`P`) and `DEPENDENCY_PARTITION_SEC` (`S`): Partition-hierarchy dependency markers.
- **Pinned Objects**: Objects created during `initdb` (such as built-in data types like `numeric`) are pinned and cannot be dropped; PostgreSQL omits `pg_depend` rows referencing pinned objects to avoid catalog bloat.
