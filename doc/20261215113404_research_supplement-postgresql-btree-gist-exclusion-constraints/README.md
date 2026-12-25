# Track H Research Supplement: PostgreSQL `contrib/btree_gist`

- **Cells**: `H268`, `H269`, `H270`
- **Batch**: `21513-b204` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Purpose and Supported Scalar Operator Classes (H268)

PostgreSQL's `btree_gist` extension (Appendix F.8) supplies GiST index operator classes that implement B-tree-equivalent comparison semantics (`<`, `<=`, `=`, `>=`, `>`, and `<>`) for scalar types including `int2`, `int4`, `int8`, `float4`, `float8`, `numeric`, `timestamp`, `timestamptz`, `time`, `timetz`, `date`, `interval`, `money`, `oid`, `text`, `bytea`, `bit`, `varbit`, `macaddr`, `macaddr8`, `uuid`, and `enum`.

- **Trusted Extension**: `btree_gist` is marked `trusted`, so non-superusers with `CREATE` privilege on the target database can install it via `CREATE EXTENSION btree_gist;`.
- **When Not to Use**: For standalone scalar lookups, a standard B-tree index is smaller, faster, and strictly preferred. `btree_gist` exists specifically to combine scalar columns with non-scalar GiST columns or to unlock GiST-only features.

## 2. Multi-Column Exclusion Constraints and KNN Distance (H269)

- **Exclusion Constraints (`EXCLUDE USING gist`)**: Standard range or geometry types support overlap (`&&`) in GiST, while scalar keys (such as `room_id` or `cage`) need `btree_gist` to participate with `=` in the same GiST index:
  ```sql
  CREATE TABLE reservations (
      room_id integer NOT NULL,
      during  tsrange NOT NULL,
      EXCLUDE USING gist (room_id WITH =, during WITH &&)
  );
  ```
  This enforces non-overlapping schedules per room atomically inside the database engine, avoiding race-prone trigger workarounds.
- **Nearest-Neighbor (`<->`) Ordering**: For numeric, temporal, and interval types with a natural distance metric, `btree_gist` provides the `<->` distance operator so `ORDER BY col <-> $1 LIMIT k` can be answered directly via an index-ordered GiST KNN scan.
- **Lossy Rechecks and Build Buffering**: Because GiST indexes can be lossy, PostgreSQL rechecks candidate heap tuples (`Rows Removed by Index Recheck`); sorted builds accelerate index creation while `buffering = on|off|auto` controls buffered build fallback.

## 3. `inet` / `cidr` Caveats and Upgrade Safety (H270)

- **Unreliable `gist_inet_ops` / `gist_cidr_ops`**: PostgreSQL documentation flags `btree_gist`'s `gist_inet_ops` and `gist_cidr_ops` operator classes as unreliable because key approximations can cause index searches to miss matching rows.
- **Core Replacement and `pg_upgrade`**: Core PostgreSQL provides native GiST `inet_ops` for `inet`/`cidr` columns. Pre-v19 databases containing `btree_gist` `gist_inet_ops` or `gist_cidr_ops` indexes fail `pg_upgrade` until those indexes are replaced with native `USING GIST (addr inet_ops)` and the old indexes are dropped.

## Sources

- PostgreSQL Documentation, _F.8. `btree_gist` -- GiST operator classes with B-tree behavior_: https://www.postgresql.org/docs/current/btree-gist.html
- PostgreSQL Documentation, _Indexes and Constraints (`EXCLUDE USING gist`)_: https://www.postgresql.org/docs/current/ddl-constraints.html
- PostgreSQL Documentation, *F.8. `btree_gist` -- GiST operator classes with B-tree behavior*: https://www.postgresql.org/docs/current/btree-gist.html
- PostgreSQL Documentation, *Indexes and Constraints (`EXCLUDE USING gist`)*: https://www.postgresql.org/docs/current/ddl-constraints.html
