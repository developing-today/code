# ID graph namespace binding leases (first slice)

Issue: [#21508](https://github.com/developing-today/code/issues/21508). This record scopes the next implementation slice after the merged UTS #39 petname, ordered-resolution and quorum work (#21747, #22461, #22534).

## Request and source

Track B's human-namespace design calls for graph-native signed `id.ns.binding/v1` records. A binding maps an upstream namespace and human path to a stable logical target, may pin a particular target version, and must carry a lease expiry. The lease allows an abandoned upstream name to lapse without changing bookmarks that already identify their target by logical ID. See [Track B §7.3–7.5](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md), especially the binding schema and the requirement that renewal preserve pinned `LogicalObjectId` bookmarks.

The current `id-store::namespace_registry::RegistryState` is a local configuration registry with deterministic caller-supplied time and `resolve_live`; it is not the shareable graph-native upstream record. The existing `NameCandidateStore` preserves signed collisions, but its candidate is not a leased namespace binding.

## Slice boundary

This PR adds the immutable signed binding record and its deterministic lease-renewal operation. It does **not** wire the record into the 6-step resolver, implement upstream storage/network retrieval, add delegation/curation records, or implement the #12921 target-change warning. Those remain later slices of #21508.

## Schema and decisions

- Store the binding as a canonical CBOR payload inside an ID signed `Envelope`, with domain `id/ns-binding` and context/schema `id.ns.binding/v1`. The envelope graph is the `namespace_id` (the upstream namespace graph); its verified signer key is the publisher identity. Signature validity does not itself prove that the signer is currently authorized by an upstream; that check belongs to the future resolver/upstream policy layer.
- Required payload fields: schema, namespace graph ID, original path components, comparison profile, opaque stable `LogicalObjectId` target, binding mode, and `lease_expires_at` in caller-supplied Unix seconds. Optional fields are `pinned_version` (an `EnvelopeId`, required exactly when mode is `Pinned`) and `supersedes` (the previous binding envelope ID).
- `FollowCurrent` has no pinned version. `Pinned` names the exact version envelope while keeping the logical target ID stable. Both modes keep the same target across a lease renewal; expiry affects whether the name is live, not the validity of a bookmark already holding that target ID.
- A binding is live iff `now < lease_expires_at`. Time is supplied by the caller; the record layer never reads a clock. Renewal is a new signed binding that preserves namespace, path, comparison, target, mode, and pinned version; it must be requested before expiry by the same publisher key, must extend the current expiry, and points `supersedes`/envelope predecessor to the prior binding. An expired record cannot be renewed through this operation; a future registry policy may allow a fresh grant after expiry.
- The wire representation is strict: unknown or missing fields, invalid path components, inconsistent mode/version, unsupported schema, wrong graph/predecessor, and invalid signatures fail closed. The first slice introduces `LogicalObjectId` as an opaque assigned 32-byte value; no identity is derived from mutable version content.

## Verified when

- An independent integration oracle signs, opens, and round-trips canonical binding bytes, and rejects unknown schema/fields and tampered signatures.
- A lease boundary oracle establishes live at `expires_at - 1` and expired at `expires_at`.
- Renewal tests prove the old binding is immutable, the new record supersedes it, the target and pinned version remain unchanged, renewal extends from the existing expiry, and expired/shortened/other-signer renewals are refused.
- The focused `id-core` binding tests pass on the exact pushed PR head; the test path is registered in `.github/test-suite-registry.json` and the ID book's identity-directory chapter describes the landed surface accurately.
