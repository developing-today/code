# Private-world holder discovery

Issue: [#23399](https://github.com/developing-today/code/issues/23399) (IDEA-0385). Follows
[#2260](https://github.com/developing-today/code/issues/2260), which shipped the public-world half in
`pkgs/id/crates/id-core/src/holders.rs`, and [#2944](https://github.com/developing-today/code/issues/2944),
which authenticated and bounded peer announcements.

## Intent

Holder discovery tells a peer which endpoints carry a blob. The public half announces real hashes on the
shared discovery topic, so it never runs for membership-gated worlds: doing so would publish a private
world's holdings. Members of a private world still need to find each other's copies. This design gives
them a way to do that which reveals nothing to non-members and reuses the existing `ProviderTable` and
`HolderAnnouncement` shapes, so the multi-provider scheduler (#2261) needs no second code path.

## Design

- **One secret per world.** Every member holds a 32-byte world discovery secret. Each membership epoch
  derives an epoch key: `blake3::derive_key("…/epoch-key/v1", secret ‖ epoch_le)`.
- **Everything else comes from the epoch key**, each under its own BLAKE3 derive-key context:
  - the gossip topic holders announce on, never the public topic;
  - an opaque world tag that names the world inside a frame, and the provider-table world key
    `private:<tag hex>`, which `is_public_world` never accepts;
  - a blinding key. A frame carries `keyed_hash(blind_key, hash)` for each held blob, never the hash.
- **Lookup.** A member who wants blob `h` blinds it and asks the provider table for
  `(private:<tag>, blind(h))`. The table stores blinded values as ordinary 32-byte `Hash` keys, so
  replacement, truncation and stale cleanup work unchanged.
- **Signed frames.** A frame is `id-private-holders/v1\n` followed by a postcard envelope of version,
  world tag, epoch, endpoint id, sorted blinded entries with range summaries, truncation flag, timestamp
  and an Ed25519 signature by the endpoint key. The signature covers a domain-separated encoding of every
  field, so a frame proves which endpoint holds the content and cannot move to another world or epoch.
  Trailing bytes are refused, as for peer announcements (#6197).
- **Rotation.** A new epoch rotates the topic, the tag and every blinded value, so a member removed at
  the epoch change cannot follow later announcements. The receiving inbox accepts the current epoch and
  the one before it during a hand-over, and nothing older.

## Bounds

- Frames are at most 16 KiB, carry at most `HOLDER_ANNOUNCEMENT_CAP` (256) entries in strictly ascending
  blinded order, and at most 8 ranges per entry, each non-empty with `start < end`.
- A frame must be within `STALE_THRESHOLD` of the receiver's clock in either direction.
- The inbox refuses a frame that is not newer than the last one it accepted from the same holder in the
  same epoch, tracks at most `MAX_PEERS` holders, and makes room for a new holder only by evicting the
  stalest holder that is already past `STALE_THRESHOLD`. When every tracked holder is fresh, the new one
  is refused, matching the peer table's rule.

## What this does not hide

- Range summaries are in the clear inside a frame. Their offsets leak approximate blob sizes to anyone
  who obtains a frame, so a holder that must hide sizes announces only `Complete` or `Unknown`.
- Within one epoch, the same blob blinds to the same value, so members can tell that two holders carry
  the same blob. That is the point of discovery. Non-members cannot, because they lack the key.
- Endpoint ids are visible to anyone who can read the topic's traffic. Hiding which endpoints take part
  in a world is out of scope.
- Distributing and rotating the world secret belongs to world membership, not to this module.

## Implementation

`pkgs/id/crates/id-core/src/private_holders.rs`: `WorldHolderKey` (derive, topic, world tag and label,
blind), `seal`, `open`, `private_holders`, and `PrivateHolderInbox` (ingest, rotate, holders). Wiring the
inbox into `id serve`'s gossip loop, and announcing for each private world a server belongs to, is the
next step.

## Verification

Unit tests in the module cover: members finding holders by real hash while frames carry no real hash;
epoch rotation changing topic, tag and blinding; refusal of another world's or epoch's frames; tampering
with the endpoint id, timestamp and truncation flag; trailing bytes, missing magic, oversize frames and
unsupported versions; non-canonical order and bad ranges; freshness bounds; truncation at the cap and
duplicate collapse; replay refusal, grace-epoch acceptance and refusal after a second rotation; and the
inbox bound with stale-only eviction.
