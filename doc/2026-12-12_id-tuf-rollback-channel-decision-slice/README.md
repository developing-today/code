# TUF-style rollback as a channel decision — design slice (IDEA-0341)

Created: 2026-12-12 · Lane 2207-E (author); landed by lane 2352-E takeover — 2207-E ended without a record and its landing was aborted unverified; live-resolved and taken over by 2352-E (bravo SUSTAIN 2026-12-11) · Issue: developing-today/code#22396 · Inventory: IDEA-0341
Source design: `pkgs/id/book/research/research-developer.md`
Depends on: publisher trust roles. Unblocks: safe update channels,
distribution.

## Statement

Update channels accept newer signed metadata and refuse older — that is
what makes rollback attacks hard, and deliberate rollbacks impossible. But
sometimes the newest release is the bad one, and the operator's correct
move is to return the channel to an older, verified state. This slice fixes
the shape of that move: a deliberate rollback is a *new* channel decision,
not a replay of old metadata.

## The contract this slice fixes

1. **A rollback is a new decision, not an old announcement.** The rollback
   is itself newly authorized channel metadata: it carries a fresh decision
   identity and sequence, names the older verified digest it returns the
   channel to, and names a checkpoint compatible with that digest. An old
   signed announcement, replayed on its own, never supersedes newer
   accepted metadata — replay resistance is unchanged.
2. **The named digest must already be verified.** A rollback may only name
   a digest the channel has previously verified and accepted. Rolling back
   to a digest the channel never accepted is not a rollback; it is an
   ordinary (and separately authorized) publish.
3. **Checkpoint compatibility is checked, not assumed.** The decision names
   a checkpoint compatible with the target digest; a verifier that cannot
   confirm the named checkpoint against the target refuses the rollback
   with the incompatibility as the stated reason.
4. **Authority is the publisher trust role, at decision time.** Authorizing
   a rollback requires the same publisher trust role that authorizes
   forward channel decisions, held when the decision is made. A rollback
   decision signed by a lesser or expired authority is refused like any
   other unauthorized decision.
5. **Accepting a rollback moves the channel forward.** Once accepted, the
   rollback decision is the channel's newest accepted metadata: subsequent
   forward decisions sequence from it, and the pre-rollback newer metadata
   is superseded *by the decision*, not rehabilitated or erased.

## Implementation steps

1. Add the rollback decision as a channel metadata kind naming target
   digest + checkpoint, sequenced like other channel decisions.
2. Verify, at acceptance: decision authority, target digest previously
   verified, checkpoint compatibility — in that order, each refusal named.
3. Record acceptance as the channel's current decision; forward sequencing
   continues from the rollback decision.

## Tests at the named layer

- Replay: an old signed announcement presented after newer accepted
  metadata is refused; the channel state is unchanged.
- Rollback: a properly authorized rollback decision naming a previously
  verified digest and a compatible checkpoint is accepted; the channel
  serves the named digest and sequences forward from the decision.
- Unverified target: a rollback naming a never-accepted digest is refused.
- Authority: a rollback decision from an authority lacking the publisher
  trust role is refused.

## Verification

This document plus the IDEA-0341 inventory update land in one PR referencing
#22396. The inventory entry is updated in the same pass, per the issue's
acceptance sketch.
