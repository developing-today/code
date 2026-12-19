# Public replay replication

Issue #28058 calls for explicit deposits and bounded pulls independent of a central site.
The public replica is a separate redb file. Its keys are SHA-256 digests of exact UTF-8
envelopes. Each predecessor claim is an ID graph succeeds triple. The graph stores
opaque bytes, including ciphertext. It never follows links automatically. Missing
parents, issuer changes and forks can be inspected without replacing old evidence.

Use the shared id.replay.public/v1 format and Ed25519 pin sets for portability.
Recheck the local trust decision on reopen and before retrieval. Pinning authenticates
the envelope only. Game validation and receipt verification are separate decisions.
Iroh endpoint allowlists gate uploads. Public reads default to pinned signatures.
Quarantined evidence needs an explicit request and a warning at the consumer.

Verified when two independently keyed Iroh hosts can copy a deposit, a third endpoint
can retrieve identical bytes from the second host, and tests reject unauthorized writes,
tampering, over-budget objects, cursor regressions and private namespaces. A shared
fixture checks the browser and native encodings. Real cross-host deployment and relay
availability require separate operational evidence.
