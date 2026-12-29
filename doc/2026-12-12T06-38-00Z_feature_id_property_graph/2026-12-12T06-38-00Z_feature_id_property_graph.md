# Property graph view of portable ID collections

Keep immutable file and directed link IDs byte-for-byte stable. Each descriptor is a vertex.
A link also projects an edge carrying the same ID. One symmetric fact has one descriptor
with ordered endpoints and an explicit undirected flag. Reciprocal facts remain separate.
Properties are independent descriptors with a subject, key and typed scalar value.
They can describe links and one another. Equal assertions coalesce by digest. Conflicting
values coexist without an implicit winner. No metadata grants authority.

Keep v1 framing for existing collections. A v2 pack is necessary for new descriptor forms.
Index both link directions and property lookup in SQLite. The index is disposable and local,
maintained on insert and backfilled for existing stores. Keep wire identity independent
of reader cache layout. Support a bounded read-only MATCH profile, SPARQL projection and
an interchange path for other graph engines. Test against a scan oracle, malformed packs,
signed name behavior, browser round trips, and an indexed lookup benchmark.
