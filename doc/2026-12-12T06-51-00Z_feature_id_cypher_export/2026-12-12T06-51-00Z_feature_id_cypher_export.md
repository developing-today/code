# Lossless Cypher projection of ID descriptors

Readers who need whole-path queries can use an existing Neo4j database. Keep the portable
SQLite collection authoritative and generate a separate offline bundle. Never ask for a
connection or credentials when exporting. A fresh database or a dedicated schema scope
is essential because the ID uniqueness constraint is shared across imports.

Export descriptor rows as typed JSON data, with fixed parameterized Cypher files. All
objects become vertices keyed by ID, including link and property descriptors. Each
directed link additionally maps to an ID_LINK relationship. An undirected link maps to
a single ID_PEER in canonical endpoint order, queried without an arrow. Use the same
ID to join a relationship to its vertex. Properties connect a subject to the assertion
vertex via ID_PROPERTY. This retains repeated keys with heterogeneous values, annotations
about annotations and all link endpoints without overwriting a structural field.

Verify real Cypher execution on a temporary local engine in Fleet. Replay a bundle to
check idempotence and use a multi-hop query to retrieve metadata about a link. Reject
corrupt inputs before writing. Leave imports, their trust decisions and lifecycle to
the database operator.
