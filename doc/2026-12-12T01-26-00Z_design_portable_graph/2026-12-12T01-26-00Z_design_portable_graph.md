# Portable graph collections

ID users want to move the relationships around a file without always moving the file,
keep multiple references to one digest, and query them across applications. A collection
is an explicit local sharing boundary. Only put records and source labels in it that can
be shared together. A recipient gets a copy. Revoking the original grant cannot recall it.

Build a local companion in pkgs/id/scripts/graph. Use ID content addresses for immutable
object descriptors, relation annotations and payloads. Keep payloads out of descriptors.
SQLite holds metadata and small bytes. Large bytes live once in a local digest bucket.
Move a consistent snapshot as a portable archive with a choice of references or complete
content. Validate the full archive before publishing the imported metadata.
Keep local owner routing preferences outside imports. Derive RDF from records and verified
local JSON on demand and run read queries with Oxigraph. Keep Atlas results scoped to
the collection. A match can suggest a record but cannot add a relationship or change routing.

Verified when two stores with different inline limits can exchange the same descriptors,
query annotations and original hashes, hydrate missing data, reject tampering, and resolve
the same label differently per owner. Check with remote integration and invariant tests.

