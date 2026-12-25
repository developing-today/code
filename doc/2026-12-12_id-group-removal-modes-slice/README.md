# Group removal modes — implementation slice (IDEA-0295)

Created: 2026-12-12 · Lane 1937-E · Issue: developing-today/code#22352 · Inventory: IDEA-0295
Source design: `doc/2026-11-02T04-44-00Z_design_group_remove_modes/2026-11-02T04-44-00Z_design_group_remove_modes.md`
Depends on: group membership events. Unblocks: predictable moderation;
content-on-removal policy (IDEA-0285 / #22342).

## Shipped membership modes

The [CLI][cli] implements `server-default`, `revoke`, `keep-prior`,
`reassign-to-group` and `transfer`. These are **grant-disposition modes**,
not content hide or purge commands. The [group log][action] resolves
`ServerDefault` through the group's current removal policy before recording
an event. It rejects a disallowed mode before that API records the removal.
The recorded event carries the resolved mode, and the CLI reports that value.

[Local log tests][tests] pin the compatibility behavior: old serialized
removals without a successor decode as `Revoke`; those with a successor
decode as `Transfer(Member)`. Do not apply the proposal's default below to
historical events. Membership removal alone does not establish any content
visibility or purge behavior; that is tracked separately under #22342.

## Proposed content moderation modes

The following names describe content behavior proposed by this design. They
are not aliases for the shipped CLI grant-disposition modes.

1. **`remove`** — membership ends; the member's existing content stays,
   attributed as before. This is the least destructive mode.
2. **`remove-and-hide`** — membership ends and the member's content is hidden
   from the group surface, recoverable by an explicit unhide. Hiding is a
   separate flag from membership voidness (per IDEA-0285: content on removal
   is kept by default, hidden only by explicit flag).
3. **`remove-and-purge`** — membership ends and the member's content is
   purged from the group. Irreversible; requires the strongest authority of
   the three modes and is never a default.

## Proposed rules

- **Server policy owns the default.** Each server publishes a removal policy
  naming the default mode per group kind; a remove call that names no mode
  resolves to the policy default, and the resolved mode — not the caller's
  omission — is what is recorded in the membership event.
- **No silent escalation.** A caller may name a less destructive mode than
  the policy default freely; naming a more destructive mode requires the
  authority that mode requires, checked at apply time, not at plan time.
- **Record the content decision separately.** A proposed content directive
  would record the resolved visibility action independently of the existing
  grant-disposition mode. Audit and visibility readers must not infer it
  from the membership mode.
- **Re-join is mode-independent.** Whether a removed member may re-join is a
  separate policy question; no mode implies a ban.

## Proposed implementation steps

1. If content behavior is persisted, give it a separate optional directive.
   Absence means no content visibility or purge action, including for
   historical events. Do not change historical grant-disposition decoding:
   `Revoke` without a successor, `Transfer(Member)` with one.
2. Resolve proposed content defaults at the server boundary, separately from
   the shipped grant-disposition policy.
3. Gate `remove-and-purge` on its authority at apply; reject with an explicit
   rejection reason (never a silent downgrade to a lesser mode).
4. Surface the resolved mode in group status/admin views.

## Proposed content-moderation tests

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

[cli]: ../../pkgs/id/crates/id-cli/src/cli/groups.rs
[action]: ../../pkgs/id/crates/id-groups/src/groups/actions.rs
[tests]: ../../pkgs/id/crates/id-groups/src/groups/log.rs
