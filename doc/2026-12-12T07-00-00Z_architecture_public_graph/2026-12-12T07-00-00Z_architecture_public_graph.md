# ID public graph on Launchpad

The public examples need a common place to read and deliberately publish chat,
forum replies and Connections collections. Reuse Launchpad's account checks
and graph-pack v1 and v2 (typed properties and symmetric links). Keep the local Roc state, offline edition, Explorer and
explicit peer destinations independent. A shared panel belongs to the host.
No app or iframe implicitly posts its inputs or copies a private graph.

D1 is the public index. Store each canonical descriptor once, index both
directions of links, and keep publication provenance separate from identity.
A pack's public ID hashes its metadata pack, independent of which bytes a
publisher includes. Content is deduplicated by BLAKE3. Commit verified large
objects to a dedicated R2 bucket before publishing references in one D1
batch. Only indexed public content is retrievable. A failed batch can leave
unreferenced bytes, never an advertised partial upload. Retrying the same
upload repairs that gap. Reconcile unreachable keys after a grace period
before enabling any deletion. Never dereference user-provided source URLs.

Verified when two independent clients can page the same feed, inspect a
reply edge in both directions, and round-trip a metadata-only pack upgraded
to a full pack under one ID. Exercise the actual Worker with D1 and R2 in
workerd. Assert that guest writes, invalid packs and foreign origins fail
and explicit destinations suppress the public default. Check the deployed
version, public reads and hosted example assets after release.

## Private storage and replication

Private data needs a separate ingress, tenant database and bucket namespace.
Never reuse the public fallback on denial, failed resolution or missing keys.
Bind the tenant and principal to the verified session. Authorize enumeration,
traversal, reads of bytes and replication separately, including each edge
endpoint and export member. A public hash alone grants no private access.
Use a Willow namespace, subspace, path and time range to intersect read
interests with granted areas. For p2panda, verify signed operations, group
membership and causal history before materializing a view. Revocation stops
future reads and replication and requires rekeying future content. It cannot
retract copies already delivered. Prevent cross-tenant equality leaks with
tenant-specific encryption and scoped object keys. Require a separate
reviewed publication to cross into the public graph.

Turso is a possible derived replica for native hosts and Atlas search.
Consume ordered changes in batches with durable per-consumer checkpoints,
verify hashes and replay idempotently. Include moderation and content
availability changes in that log before enabling it. Do not mirror sessions,
private grants or every read. Measure lag, rows written per change and
rebuild cost before enabling a second database. D1 stays authoritative.
