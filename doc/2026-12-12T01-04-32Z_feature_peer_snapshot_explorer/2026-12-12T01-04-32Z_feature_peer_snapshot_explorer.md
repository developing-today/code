# Compare two ID snapshots locally

A first-time user can try a sample, open two small bridge export JSON files, and see which signed changes appear in each copy. Keep both files in the tab. Reuse the hosted event verifier and reconstruct the object and blob sets to check citations before offering file recovery. Signed headers establish authorship by a key. The comparison does not establish ownership, chain completeness or authorization to import.

Use the ID Willow Area wire format from id-core for portable filters. For this view the namespace is `id.events.v1` and the path is [kind, author hex, event id hex]. Match whole path components. Reject time limits because these headers carry no event clock. A saved view contains only the selected prefix and grants no access. No live Willow protocol or peer transport is implied.

Verified when the shared bridge fixture opens, tampering with either a signature or a file is refused, comparisons agree with set difference, and a saved view matches the canonical Area model. Run `node --experimental-transform-types --test pkgs/id/peer-explorer/view.test.ts` with Node 24.
