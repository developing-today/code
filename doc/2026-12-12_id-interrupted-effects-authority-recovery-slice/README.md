# Recovering authority across interrupted effects — design slice (IDEA-0325)

Created: 2026-12-12 · Lane 2207-E (author); landed by lane 2352-E takeover — 2207-E ended without a record and its landing was aborted unverified; live-resolved and taken over by 2352-E (bravo SUSTAIN 2026-12-11) · Issue: developing-today/code#22384 · Inventory: IDEA-0325
Source design: `pkgs/id/book/research/research-contracts.md`
Depends on: MCP bridge #7917, messaging #2036. Unblocks: retry contract
adoption.

## Statement

One command can produce three things that do not share a fate: a durable
intent (recorded before anything external happens), an external effect (an
action at a provider), and receipts (separately readable evidence of what
occurred). When the response is lost mid-command, the caller cannot tell
whether the effect happened. When a grant changes in the same window, the
caller also cannot assume the authority under which a retry would run.
This slice fixes the recovery model: the expected effect count stays one,
and uncertainty is reported, never papered over by re-execution.

## The model this slice fixes

1. **Intent first, and intent is the identity.** The durable intent is
   recorded before the effect is attempted, and it is the unit of
   recovery: every receipt, retry, and audit read names the intent, not
   the attempt. Attempts are many; the intent — and its permitted effect —
   is one.
2. **Receipts are read before any retry.** After a lost response, recovery
   reads the receipts for the intent. A receipt showing the effect
   completed ends recovery: the command is done, and no second effect is
   attempted. A receipt showing the effect was refused ends it the other
   way. Only the absence of a decisive receipt leaves the question open.
3. **No receipt + idempotent provider: retry under the intent.** If the
   provider offers idempotency keyed on the intent's identity, a retry is
   safe and permitted: the provider, not the caller, guarantees the effect
   count stays one.
4. **No receipt + non-idempotent provider: report uncertainty.** If the
   provider offers no idempotency, recovery does *not* re-execute. The
   intent is marked uncertain — effect state unknown — and surfaced as
   such. A human or a later reconciliation resolves it; the system never
   trades a possible duplicate effect for a tidier status.
5. **A grant change binds the retry, not the past.** If the caller's grant
   changed after the intent was recorded, a permitted retry runs under the
   *current* grant and is refused if that grant no longer covers the
   effect. The already-completed effect, if any, is not undone by the
   grant change; authority recovery governs what may happen next, not
   what already happened.

## Implementation steps

1. Record durable intents with a stable identity before effect attempts;
   key provider idempotency on that identity where offered.
2. Make receipts separately readable by intent identity, independent of
   the command's response path.
3. Implement recovery as: read receipts → conclude, retry (idempotent
   providers, current grant), or mark uncertain (non-idempotent
   providers) — never a fourth path.

## Tests at the named layer

- Lost response, effect completed: recovery reads the receipt and
  concludes; the provider sees exactly one effect.
- Lost response, idempotent provider, no receipt: recovery retries under
  the intent identity; the effect count stays one.
- Lost response, non-idempotent provider, no receipt: the intent is
  marked uncertain and no second effect is attempted.
- Grant revoked mid-window: a pending retry is refused under the current
  grant; a completed effect is left standing and reported as completed.

## Verification

This document plus the IDEA-0325 inventory update land in one PR referencing
#22384. The inventory entry is updated in the same pass, per the issue's
acceptance sketch.
