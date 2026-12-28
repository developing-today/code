# Private catalog pages

The private Explorer store accepts `GET /try/store/api?page=1` after its existing
membership check. The public Launchpad and community curation routes do not
enable this option. Discovery returns visible publications only, including for
curators. A result grants no download, execution or publisher authority.

Use `limit` from 1 to 40 (default 20), `genre` and `category` slugs, or `q`
with up to six words in 128 characters. Search uses complete words in names,
titles and tags after Unicode NFKC normalization and lowercasing. All supplied
filters must match. The default order is bundled IDs followed by publication
IDs, each ascending. Editing a title leaves its position unchanged.

Pass the opaque `nextCursor` back as `cursor` with the same filters. A null
cursor ends the traversal. A non-null cursor can accompany an empty page
when a sparse intersection has more candidates. The server rechecks visibility
on each page. Inserts earlier than the current position require a refresh.

`counts.atLeast` reports a lower bound for the published listings and apps
visible to this server for `counts.query` at `counts.observedAt` in UTC.
Versions count visible app bindings with a declared version. Variants require
a version and a known build digest. The private release history stays private.
A single term uses maintained counts. A compound query counts matching rows
observed in the current bounded window. Client code must not add overlapping
floors across pages.

## Verification

Run `node --test test/catalog-pages*.test.mjs` from `pkgs/id-explorer` on Fleet.
The scale test seeds 100,000 SQLite listings before migration, records index
preparation separately, then measures 30 consecutive 40-item pages per query.
It verifies keyset order, counts and query plans. The fixture size does not
set a product limit.
