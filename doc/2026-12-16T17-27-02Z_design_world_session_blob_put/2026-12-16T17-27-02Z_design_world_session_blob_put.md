# Supported world-session blob upload from shells

## Request

Issue #26747 follows #26049, which asked `id-tui-shell` for a contract-checked blob announcement frame. The current F13.1 contract is revision 27 and has no such frame; `ClientFrame` has no decoder or host handler for it. A builder-only change would be unusable, and a hash-only announcement would claim content the host cannot verify or serve.

## Decision

Add an explicit joined-session `blob_put` client frame carrying the client's 64-character Iroh content hash and base64 content, with a `blob_stored` reply carrying the host-computed hash and byte count. This is a small shell-facing adapter over the existing world `blob.put` capability, not a second blob-storage implementation. The host recomputes and compares the hash; the client cannot announce unrelated bytes under an arbitrary address.

```text
shell --blob_put(hash, data_base64)--> world session
shell <--blob_stored(hash, size)-------- world session
```

The joined session's capability is supplied by its existing `join`, and the world actor rechecks participant scope and the world's `blob.put` capability grant at the effect boundary. The world session routes accepted bytes through the same world-boundary, content-addressing, deduplication, byte/count ceilings and journal path used by the existing `blob.put` capability. The host rejects malformed base64, malformed/mismatched hashes, revoked/expired/insufficient capabilities, read-only worlds, and quota violations before acknowledging. Storage is world-local; only the existing world-scoped `blob.get` path can retrieve it. A duplicate content hash is idempotent and creates no second `BlobStored` journal entry. Existing `blob.delete` remains the lifecycle removal operation.

The frame limit is the existing F13.1 1 MiB maximum. The blob payload limit is the existing `id-caps::world_caps::MAX_BLOB_BYTES` (4096 bytes); base64 uses at most `MAX_BLOB_ENCODED_BYTES` (5464 bytes), leaving room for JSON framing. `hash` in the reply uses the existing lowercase hexadecimal Iroh blob id format. No peer-visible or cross-world announcement is implied.

## Alternatives considered

- **Add only `blob_announce(hash, size)`: rejected.** The host cannot verify or store bytes from an untrusted hash/size assertion; it would create metadata without the existing content-addressed journal entry.
- **Reuse `install_begin/chunk/end`: rejected.** That opening-phase admin protocol installs executable modules, not participant-owned blobs, and would mix unrelated authorization and lifecycle semantics.
- **Tell the TUI to issue an application `blob.put` call through input:** rejected as the only route. It depends on each guest exposing its own upload command and does not give the generic shell a supported file/blob path.

## Work plan

1. Extend shell contract revision, typed client/server frames, joined-session handling, and the TUI builder/fold with `blob_put`/`blob_stored`.
2. Add an actor command that authorizes the joined participant and invokes the existing `blob.put` execution path; avoid duplicating hash, quota, journaling, or capability policy.
3. Test contract phase, authorization/refusal, valid content/hash, malformed base64, max-size and over-size, dedupe, and receipt folding. Keep all existing frame and capability-statement sync tests green.

## Verified when

A contract-checked TUI `blob_put` at the maximum supported content size is accepted for a participant with `blob.put`, the reply hash recomputes from the bytes, and a same-world `blob.get` retrieves them; malformed/oversize content and insufficient or revoked capability are refused, with no journal entry or blob mutation. The targeted shell-contract and id-worlds tests, plus id-tui-shell builder/session tests, establish this on the exact tested SHA.
