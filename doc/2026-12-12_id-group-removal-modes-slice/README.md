# Group removal modes — implementation slice (IDEA-0295)

Created: 2026-12-12 · Lane 1937-E · Issue: developing-today/code#22352 · Inventory: IDEA-0295
Source design: `doc/2026-11-02T04-44-00Z_design_group_remove_modes/2026-11-02T04-44-00Z_design_group_remove_modes.md`
Depends on: group membership events. Unblocks: predictable moderation;
content-on-removal policy (IDEA-0285 / #22342).

## Statement

Removing a member from a group is not one operation. Today the effect of a
remove call — on the member's content, on their history visibility, and on
re-join — is implied by the call site. This slice makes removal modes
explicit, named, and defaulted by server policy.

## The modes (the contract this slice fixes)

1. **`remove`** — membership ends; the member's existing content stays,
   attributed as before. This is the least destructive mode.
2. **`remove-and-hide`** — membership ends and the member's content is hidden
   from the group surface, recoverable by an explicit unhide. Hiding is a
   separate flag from membership voidness (per IDEA-0285: content on removal
   is kept by default, hidden only by explicit flag).
3. **`remove-and-purge`** — membership ends and the member's content is
   purged from the group. Irreversible; requires the strongest authority of
   the three modes and is never a default.

## Rules

- **Server policy owns the default.** Each server publishes a removal policy
  naming the default mode per group kind; a remove call that names no mode
  resolves to the policy default, and the resolved mode — not the caller's
  omission — is what is recorded in the membership event.
- **No silent escalation.** A caller may name a less destructive mode than
  the policy default freely; naming a more destructive mode requires the
  authority that mode requires, checked at apply time, not at plan time.
- **The event records the mode.** The membership event emitted for a removal
  carries the resolved mode verbatim, so every downstream surface (content
  visibility, audit, re-join checks) reads one fact instead of re-deriving
  intent from the call.
- **Re-join is mode-independent.** Whether a removed member may re-join is a
  separate policy question; no mode implies a ban.

## Implementation steps

1. Add the mode enum to the membership event schema, defaulting absent modes
   in historical events to `remove` (the least destructive reading).
2. Thread the resolved mode through the remove executor; resolve defaults
   from server policy at the server boundary.
3. Gate `remove-and-purge` on its authority at apply; reject with an explicit
   rejection reason (never a silent downgrade to a lesser mode).
4. Surface the resolved mode in group status/admin views.

## Tests at the named layer

- Policy-default resolution: a modeless remove under each published policy
  records the policy's mode in the emitted event.
- Escalation: a caller without purge authority naming `remove-and-purge`
  is rejected; the membership is unchanged.
- Content interaction: `remove` keeps content visible, `remove-and-hide`
  hides it, and an unhide restores it — membership voidness alone never
  hides content.

## Verification

This document plus the IDEA-0295 inventory update land in one PR referencing
#22352. The inventory entry is updated in the same pass, per the issue's
acceptance sketch.
