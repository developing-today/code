# Launchpad catalog reads across many viewers

The store used to prepare its schema and aggregate the whole visit table
for every catalog GET. A registry can contain 100,000 visit rows. The same
SQL and JSON work recurred even for identical guest views. Authenticated
viewers also queried memberships by member through a namespace-first index.

## Invariants

- Keep one catalog per storage object in memory and one serialized public
  projection per SQL handle. A fresh instance serves a cold read. The weak
  keys let an evicted object and its catalog be collected.
- Use the current actor, memberships, follows, pins and upload limit on
  each request. Administrators bypass the public projection. Responses
  remain private and browser caching remains disabled.
- The read is synchronous. Invalidate before changing listing metadata,
  visible aliases, suspension, publication, downloads or occupancy. A
  rollback then costs a cold read. The final R2 publish follows the same
  path. Catalog writers must use these mutation methods.
- Recompute at the earliest live lease expiry, including the exact boundary,
  or on a backwards clock. A monotonic same-shard renewal only extends a
  live lease. Keeping the earlier expiry remains correct.
- The API still returns the whole listing set. Wire bytes, client JSON
  parsing and a first read after a public change still scale with catalog
  size. This change does not alter lease admission or publication limits.

## Verification

In a Fleet job rooted at `pkgs/id-explorer`, run
`node --test test/catalog*.test.mjs test/store.test.mjs` and
`node test/catalog-burst.mjs`. The first compares every response with a
fresh SQLite projection, including a generated mix of lease and account
changes. The second uses synthetic actors and the store handler over local
SQLite. It compares rebuilding the catalog per request with a long-lived
store under a fixed fixture. It measures SQL counts and wall time in batches
of 32. This omits public authentication, transport and production storage.
Run `node test/store-worker.mjs` after installing the package dependencies
to exercise actual workerd storage and replacement through R2.
