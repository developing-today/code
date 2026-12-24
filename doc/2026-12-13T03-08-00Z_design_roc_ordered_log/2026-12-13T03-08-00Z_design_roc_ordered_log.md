# Ordered replica logs for portable Roc applications

Checklist and Shared Calendar use the same replica algorithm. Importing each
operation by searching the accumulated history and rebuilding its ordered
prefix makes ordinary restores and synchronization quadratic. A reconnect
often repeats almost the entire local history.

Provide `OrderedLog` in `id-sync` with a stable string identity function
and a strict total order over operations. These are deliberately separate.
The identity in both apps is the writer and sequence number. Replay order
also includes the logical clock. A second copy of a known identity must
never replace the local operation, even with a changed clock or payload.

Normalize each decoded replica once. Keep the first valid input for an
identity, then establish its order. During sync build a temporary index of
local identities, filter already known operations and merge the two ordered
streams. Storage and transport retain the existing snapshot and command
formats. Keep an index only during the call so a stale index cannot survive
restore. This trades temporary linear space for fewer scans. Projection,
authorization, transport limits and the cost of constructing snapshots
remain application and host concerns.

**Verified when** the shared functions agree with a small independent
insertion model under permutations, duplicate IDs, overlapping histories
and ties. The compiled checklist and calendar must restore and merge
large histories, preserve earlier payloads and replay without adding a
second copy. Rebuild their standalone browser modules and check results
through the same WebAssembly adapter a customer uses.
