# Bounded ranked tag search

A request for one result or a count used to sort every match in both
independent implementations, retain all matching names and ship a full
response to a peer. The client applied exclusions and limits after receipt.

## Contract

Keep name-before-hash classification, case-insensitive substring matching,
exact, prefix and contains quality, the existing tie preference and listing
order inside ties. Concatenate query results in input order before applying
the global first or last limit. Report listing failures even after enough
rows have matched.

Share a streaming rank collector across the store scanner and metadata
server. A count retains no rows. First and last windows retain at most
4,096 rows per request across six stable queues with an 8 MiB working
budget. Failing the budget returns a diagnostic, never partial results.
Input scanning remains linear in tag count for each query. No new index,
cursor or snapshot semantics are implied.

Append request and reply discriminants to `/iroh-meta/3`. Older peers
reject unsupported frames as malformed. Retry the existing read on that
specific response and remember the downgrade for this batch. Preserve
transport, authorization and storage errors. Keep exclusion strings
private to the caller. Explicit full listings, larger windows, legacy peers
and remote searches with exclusions use the original full reply and
64 MiB client receive limit. Local searches can filter while scanning.
Reuse one connection or local blob store for a batch.

## Verification

Verified when stable reference sorting agrees with streaming selection
across ties, preferences, first and last limits, a large input retains only
the requested rows, legacy and failure paths stay distinct, and the same
CLI invocation gives the expected filtered order and count against local
storage and a running server.
