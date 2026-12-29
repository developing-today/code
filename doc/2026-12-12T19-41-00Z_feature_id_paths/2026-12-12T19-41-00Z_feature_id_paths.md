# Local graph paths and search bindings

Allow one through six relationship patterns in a read-only MATCH. Consecutive
hops join on the shared endpoint. Comma-separated segments must reference at least
one earlier variable. This includes using a link ID as an endpoint, for example
finding evidence about a citation. Keep each relationship ID unique along a trail
but allow returning to a vertex. Do not collapse independent paths or parallel claims.

Reuse the existing four directions, exact identifier and filter rules and structural
properties. Pick an anchored edge ID or endpoint first regardless of where it was
written, then expand using indexed adjacency. Cap work for the entire query,
including failed branches. Do not rebuild an RDF projection to follow links.

Optional collection search binds any one variable to each ranked hit. Emit its
original rank evidence separately from persisted fields. Empty search results
never broaden to all links. No change to descriptor identity, wire format,
publication scope, store permissions or trust decisions. Check legacy queries,
scan-oracle path equivalence, cyclic paths, ranking, limits and query plans.
