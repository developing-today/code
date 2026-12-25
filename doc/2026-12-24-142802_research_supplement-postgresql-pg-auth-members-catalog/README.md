# Research Supplement: PostgreSQL `pg_auth_members` System Catalog

- Batch: `21513-b646` (`offset-producer-seat`)
- Track / Cells: Track H (`H853-H855`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://www.postgresql.org/docs/current/catalog-pg-auth-members.html

## Overview

The PostgreSQL system catalog `pg_auth_members` records membership
relationships between roles (`pg_authid`). Any non-circular directed graph of
role memberships is permitted. Because user and role identities are
cluster-wide, `pg_auth_members` is physically shared across all databases in a
cluster (one copy per cluster, not one per database).

## Core Schema Columns

1. **`oid` (`oid`)**: Row identifier for the membership grant entry.
2. **`roleid` (`oid`, references `pg_authid.oid`)**: ID of the role that has a
   member.
3. **`member` (`oid`, references `pg_authid.oid`)**: ID of the role that is a
   member of `roleid`.
4. **`grantor` (`oid`, references `pg_authid.oid`)**: ID of the role that
   granted this membership, enabling provenance tracking and scoped revocations.
5. **`admin_option` (`bool`)**: True if `member` is permitted to grant
   membership in `roleid` to other roles.
6. **`inherit_option` (`bool`)**: True if `member` automatically inherits the
   privileges of `roleid` without explicitly running `SET ROLE`.
7. **`set_option` (`bool`)**: True if `member` is allowed to execute
   `SET ROLE` to assume `roleid`.

## Implementation Notes for Authorization Specs

- Enforce acyclicity checks on `(roleid, member)` edges when modeling role
  graphs derived from `pg_auth_members`.
- Model `inherit_option` and `set_option` independently: a role can hold
  `SET ROLE` capability without automatic privilege inheritance, or vice versa.
