# Native portable graphs for ID apps

The main binary should read and write the same local graph and pack bytes as
the portable collection tools. A caller chooses a collection. Its descriptors
are unsigned local data. They confer no ability to resolve a locator, verify a
signature, inspect another user's store or publish a graph.

## Boundaries

* ID Core owns canonical descriptors, BLAKE3 identity, graph matching, dependency
  selection, and pure evaluation on an explicit snapshot. Replaying the same
  operation list against the same snapshot must yield the same IDs. Neither
  storage nor system time is an input to that function.
* The native host owns SQLite, file handles, verification of source bytes, local
  cache placement and user-directed pack transfers. Apps may return structured
  operations, never arbitrary SQL, filesystem destinations or executables.
  A host authorizes the caller and chooses a dedicated collection before
  applying a plan. Pure evaluation and read-only queries need no write grant.
* Cross-device selection follows referenced endpoints and assertion subjects.
  Additional aliases and properties require explicit selection. Scoped repair
  binds a request and its response to the reviewed reference inventory. Payload
  length, hash, canonical encoding and dependency closure are checked before
  accepting data.

## Verified when

Build the main binary on Fleet. Exercise plans and queries, links to links,
stable IDs, failed batches, filtered packs, missing bytes and alternate storage
thresholds. Compare real outputs with the independent Python reader and writer.
The existing signed graph, world and live subscription paths retain their
authority checks. No ambient app capability is added.
