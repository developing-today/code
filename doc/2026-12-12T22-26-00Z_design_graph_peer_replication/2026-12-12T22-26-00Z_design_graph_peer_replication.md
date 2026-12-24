# Signed names and one-shot graph replication

A device should be able to publish a few named roots, give another device a reference copy, then send only missing bytes on a later sync. A recipient can retain and re-export a copy. The sender must be able to name the intended reader and inspect the selection before sharing.

## Decisions

- Reuse ID's Iroh identity. A signed name is an ordinary portable property on a target descriptor. Its key commits to an exact owner and path. Verification binds the target, path, generation and issue time to the signer. The existing signed policy pins and server namespace registry remain independent. A host explicitly chooses whose names to resolve.
- Merge immutable descriptors by set union. For each owner and path, project the maximum signed generation and keep all equal-generation heads. Delivery order and duplicates have no effect. A later generation covers earlier ones. A fork can be reconciled after reading both heads. Generations do not imply real time or freshness. Isolated devices may still see an old value, and the signer can choose a higher generation. No global writer election or deletion is implied.
- Use the local Willow area algebra on the verified current heads. A prefix is a list of components, times are signed seconds with exclusive upper bounds. A selected assertion brings its target and ordinary graph dependencies. Preview the complete closure. A time filter does not authorize access or order writes. Use an indexed property lookup for exact resolution.
- Use a dedicated one-shot Iroh protocol with a pinned canonical reference inventory. Authorize the authenticated endpoint before releasing descriptors. Allow an explicit user, or a current direct reader from the sender's local signed p2panda group state. When both are supplied both must hold. Local membership reflects only events received so far. Recheck at the payload request. Never grant access from imported name assertions or caller-supplied roster data.
- Both ends opt in to source transfer. Rehash cached bytes on the receiving device, request only missing hashes and stream them in canonical order. Bound metadata, aggregate transfer, time and memory. Stage content before committing the verified inventory. Rerunning repairs a damaged cache without duplicating aliases. The sender does not learn a complete inventory of the reader.
- This is an explicit snapshot transfer between two online processes. Continuous subscriptions, Willow wire reconciliation, forwarding a private group event log, nested delegation and revocation of already distributed bytes are outside this change.

## Verification

**Verified when** the two device views converge, repeat sync sends zero source bytes and unauthorized viewers receive no inventory. Compare replicated and local views after different arrival orders and concurrent writes. Reject forged claims and unauthorized endpoints. Exercise real direct Iroh loopback, reference-only sync, first hydration, repeat sync and a damaged cache. Check reader removal with signed group operations and preserve the existing portable pack interoperability suite.
