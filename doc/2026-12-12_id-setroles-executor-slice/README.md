# SetRoles executor wiring — design slice (IDEA-0262)

Created: 2026-12-12 · Lane 2207-E (author); landed by lane 2352-E takeover — 2207-E ended without a record and its landing was aborted unverified; live-resolved and taken over by 2352-E (bravo SUSTAIN 2026-12-11) · Issue: developing-today/code#22320 · Inventory: IDEA-0262
Source design: `pkgs/id/book/concepts/capabilities.md`
Depends on: role_config types (shipped), admin frames / the admin role path
(#13237). Unblocks: agents-as-citizens role configuration in practice.

## Statement

World manifests can carry a versioned `[role_config]` table. Plan and diff
already thread it as a reported-only SetRoles step: the step is visible,
diffable, and reviewable, but the wire executor refuses SetRoles in apply
until the admin role path lands (#13237). This slice fixes the apply-path
contract the executor must satisfy when that gate opens, so the wiring is a
mechanical change against a decided design rather than a design made under
implementation pressure.

## The contract this slice fixes

1. **Refusal until ready, by name.** Until the admin role path lands, apply
   of a plan containing SetRoles fails with an explicit rejection reason
   naming the unmet dependency (#13237) — never a silent skip of the step,
   and never a partial apply of the rest of the plan presented as success.
   The reported-only plan/diff behaviour does not change.
2. **Authority is checked at apply, not at plan.** Planning a SetRoles step
   requires no role authority (plans are reports). Applying one requires the
   admin role over the target world at apply time, evaluated against the
   authority state at the moment of apply — a plan authored while the caller
   held the role does not carry that authority forward.
3. **The step applies atomically or not at all.** A SetRoles step replaces
   the world's role table with the manifest's `[role_config]` content as one
   unit. There is no per-role partial application: if any role assignment in
   the table is invalid at apply (unknown role, malformed principal), the
   whole step rejects and the prior table stands.
4. **Version skew is a rejection, not a coercion.** The executor accepts
   exactly the `[role_config]` versions it knows. A manifest carrying a
   newer table version rejects at apply with the version named; the executor
   never down-converts a table it does not fully understand.
5. **The apply records the outcome.** The applied step records the resulting
   role table digest in the apply receipt, so a later plan/diff can show
   drift between the manifest table and the applied table instead of
   re-deriving it.

## Implementation steps (when #13237 lands)

1. Replace the executor's unconditional SetRoles refusal with the gated
   path: dependency check, authority check, version check, atomic replace.
2. Thread the resulting table digest into the apply receipt.
3. Keep plan/diff output unchanged — the step was already reported; only
   its apply behaviour changes.

## Tests at the named layer

- Refusal: a plan containing SetRoles, applied before the admin role path
  is available, rejects with the dependency named and applies nothing.
- Authority: apply by a caller without the admin role at apply time rejects;
  the role table is unchanged. Apply by a caller holding the role succeeds.
- Atomicity: a table with one invalid assignment rejects whole; the prior
  table stands.
- Version: a manifest with an unknown `[role_config]` version rejects with
  the version named.

## Verification

This document plus the IDEA-0262 inventory update land in one PR referencing
#22320. The inventory entry is updated in the same pass, per the issue's
acceptance sketch. The executor code change itself stays gated on #13237.
