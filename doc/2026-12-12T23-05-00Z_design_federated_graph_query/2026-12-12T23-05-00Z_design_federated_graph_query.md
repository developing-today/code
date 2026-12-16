# Querying distinct ID graph collections

People want to join large collections without pooling all their data or giving every system access to every other one. A small device should be able to ask a trusted upstream server through a known neighbor and see which answers it received. Moving source bytes should be a separate explicit choice.

## Design

- For local stores, use the native property graph grammar, stable IDs and SQLite indexes. Select candidates for relation-constrained patterns before materializing snapshots. For a union, do not prune by a bound neighborhood within a single shard. A later edge could be reachable only through another shard.
- For remote graphs, let the requester sign the exact ordered Iroh keys on each path, the compiled query, result mode, validity interval and direct-return choice. Each hop checks the connection's actual sender, the origin, path position, local forwarding rules and relation scope. Peers resolve next hops using local tickets. Limit route depth, breadth, requests, elapsed time, input size and returned bytes. An intermediary cannot silently extend the signed path. A path states the allowed route and gives no proof of honest behavior by a trusted participant.
- Route policy is a local operator decision. Rank eligible paths with local trust and capacity hints and first-hand success and relevance history. Reject loops before dialing. Do not add peers from incoming queries, results, graph content or reputation updates.
- On a complete query, each destination executes its own plan and returns signed projected IDs. With explicit permission at both ends a reference or small full pack may accompany those rows. Verify its exact closure before import. A separately authorized graph offer handles larger payloads. For split searches, send one-hop fragments and join projected IDs locally. Intermediate results expose more than a final projection, so this is opt-in and carries no content.
- A return may go back through the relay or over an authenticated connection to the origin. Signatures bind a reply to a fresh query and its selected responder. They do not prove completeness, truth of an annotation, or reputation. Report unavailable paths and result limits. Treat forwarded query text, constants and normal routed replies as visible to trusted relays.
- Keep the existing graph file formats, one-shot transfers, namespace authority and p2panda membership model separate. Publishing a query service explicitly opens the selected local collection to its configured readers for the allowed relations. It must never grant access to neighboring filesystem paths.

## Verification

**Verified when** a real Iroh chain returns the intended IDs in both modes, a split plan joins edges held on different nodes, an unauthorized query returns no rows, a disconnected route leaves other answers usable, reference transfer works without content and full transfer recovers the exact bytes. Exercise malformed requests, forged answers, index selection, deduplication, path bounds and merging against independent fixtures. Run targeted checks through Fleet.
