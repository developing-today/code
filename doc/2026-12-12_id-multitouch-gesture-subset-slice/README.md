# Multi-touch in the gesture subset — design slice (IDEA-0263)

Created: 2026-12-12 · Lane 2207-E (author); landed by lane 2352-E takeover — 2207-E ended without a record and its landing was aborted unverified; live-resolved and taken over by 2352-E (bravo SUSTAIN 2026-12-11) · Issue: developing-today/code#22321 · Inventory: IDEA-0263
Source: `pkgs/id/crates/id-worlds/src/world_session/gesture.rs:27`
Depends on: gesture design Decision 4 revisit. Unblocks: multi-touch
interaction in worlds on touch shells; IDEA-0662.

## Statement

In the v1 world-session gesture subset, a second simultaneous contact is
refused producer-side as `multi_touch_deferred`, alongside the pinch and
stylus-hover exclusions (Decision 4). The refusal is correct for v1 — the
subset's guarantees are stated per single contact — but it is a deferral,
not a verdict. This slice fixes how the Decision 4 revisit admits a second
contact without weakening the guarantees v1 consumers already rely on.

## The contract this slice fixes

1. **Admission is a subset version change, never a silent widening.** A
   session negotiates the gesture subset version it speaks. Subset v1 keeps
   Decision 4 exactly as-is: second contact refused as
   `multi_touch_deferred`. Multi-touch exists only in a later subset
   version, negotiated explicitly; a v1 peer never receives a gesture it
   did not agree to interpret.
2. **Contacts are identified, gestures stay per-contact.** In the admitting
   subset, each simultaneous contact carries a stable contact id for its
   lifetime, and the existing per-contact gesture vocabulary (down, move,
   up, cancel) is unchanged — multi-touch is two contact streams, not a new
   compound gesture type. Compound interpretations (pinch and friends) are
   the consumer's composition of contact streams, not producer events.
3. **Refusal semantics survive admission.** A producer that cannot honour a
   second contact in an admitting session still refuses it explicitly —
   the refusal names the contact and the reason — rather than dropping the
   contact silently or merging it into the first contact's stream.
4. **Pinch and stylus hover stay excluded.** This revisit is about a second
   contact only. Pinch as a producer gesture and stylus hover remain
   excluded, each awaiting its own decision; admitting multi-touch does not
   smuggle either in.
5. **Ordering is per-contact.** Events order within a contact stream; no
   cross-contact ordering is promised beyond arrival timestamps, so
   consumers cannot come to depend on an interleaving the producer does not
   guarantee.

## Implementation steps

1. Add subset version negotiation to the world session, defaulting to v1.
2. In the admitting subset, thread contact ids through the gesture producer
   at `gesture.rs` and stop applying the blanket second-contact refusal to
   negotiated sessions.
3. Keep the v1 refusal path byte-for-byte for v1 sessions.

## Tests at the named layer

- v1 session: a second simultaneous contact is refused as
  `multi_touch_deferred`, exactly as today.
- Admitting session: two simultaneous contacts produce two identified,
  independent gesture streams; ending one does not disturb the other.
- Refusal in an admitting session: a producer-side refusal of a second
  contact is explicit and named, and the first contact's stream is
  unaffected.
- Exclusions: pinch and stylus-hover inputs remain refused in both subset
  versions.

## Verification

This document plus the IDEA-0263 inventory update land in one PR referencing
#22321. The inventory entry is updated in the same pass, per the issue's
acceptance sketch.
