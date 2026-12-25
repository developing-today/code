# Indexed graph history and namespace pages

Design for ID, Launchpad and Explorer

## Reads at scale

A hot owner can have millions of signed paths. Seek by owner and path components, then verify candidate descriptors and signatures exactly as for a small store. Bound path pages, keeping concurrent claims together. Select incident edges by direction and relation wherever the query already constrains them. Preserve existing behavior for unconstrained queries and fail explicitly on resource limits.

Keep public activity in the existing graph. Use monotonic event sequences, indexed keyset pagination, and a bounded join to public conversation context. Avoid copying messages or indexing source bytes. Permit operators to route historical windows to immutable, disjoint D1 snapshots. The writable primary retains responsibility for writes, object identity, live rooms and media. Bound database fan-out per request, even for sparse filters. Do not provision infrastructure or switch live data sources as part of this change.

## Privacy and clients

Launchpad reads public graph events directly. Authenticated Explorer members get a read-only public feed through a fixed internal route, with no forwarded cookies, Access identity or arbitrary destinations. Keep personal authorship filters on Launchpad. Exclude private conversations, alternate targets and local saves. Recent apps are a separate opt-in, device-only list of launcher identifiers, never shared with the public feed.

## Verification

Exercise seek plans, concurrent claims, filtered pages, dense neighborhoods, reverse lookups, cursor boundaries, missing snapshots and authentication. Check public and private worker behavior and mobile interactions. Measure synthetic large indexes separately from remote end-to-end performance. Record which data and indexes are actually populated. A successful simulation does not establish production latency or storage capacity.
