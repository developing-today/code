# Expressive queries over immutable ID graphs

People need to search annotations on links, represent relationships between relationships and find closed paths. An app should be able to ask the same question about its own proposed changes or a persistent collection without network or filesystem access in the evaluator.

## Representation

A named node uses a canonical JSON document containing a namespace and name. Its identity is stable without any database allocator. Additional properties and relationships are separate descriptors. Reconstruct the node descriptor on read before recognizing the namespace. An ordinary name carries no authority to speak for an Iroh key. Use signed namespace bindings for that purpose.

A link has its own ID. Its endpoints can be files, nodes, other links or properties. A cycle in the relationship graph does not require a circular hash definition. Create the endpoints, then create separate links connecting them in a loop. This also works when the endpoints are themselves link descriptors. A forward reference to an unbuilt descriptor remains invalid.

## Query design

Extend the existing pure request and parser with standalone descriptor scans, repeated endpoint variables, predicates and projected views. A pattern may use a link ID as an endpoint before inspecting its own endpoints. Each actual link can occur only once as a traversed edge in a trail.

Validate every variable and expression before performing a read. Apply scalar tests and boolean expressions before projection. Group by plain fields when an aggregate is present. Deduplicate and order before pagination. Reject work over budget instead of returning a truncated aggregate. Keep the simple ID path fast. SQLite must load all required assertion keys, even for properties supplied by another store. A first-page optimization is valid only when the page cannot be changed by later predicates, self-loop checks, grouping or sorting.

The sharing and federation contracts carry IDs. Never infer share roots from arbitrary property values or expand a remote read into a scan. A split filter is valid only when its entire expression can be evaluated at a responsible hop. Preserve full-pattern queries for predicates that require a single collection. Neither pure evaluation nor query syntax can grant a read capability.

## Shortest paths and cycles

A fixed MATCH gives the caller control over the shape and fields. Use a separate bounded breadth-first search when the length is unknown. The same search should run over pure app data and a store-backed adjacency provider. Only explicit links count as steps. If start and end are equal, look for the shortest non-empty cycle. Do not count turning around on a single undirected edge. Use a deterministic edge ID order to break ties and distinguish work exhaustion from an empty result. Preserve the identity of any traversed edge for subsequent property or evidence queries.

## Verification

**Verified when** pure, native, federated and joined-store fixtures agree for supported cases. Check missing and repeated properties, numeric types, direction, cycles, link references, malformed input, stable ordering, cardinality and limits. Run the native graph and core suites, CLI and Iroh fixtures through Fleet.
