# Queue/status label contradiction cleanup — reconciliation rules and audit (IDEA-0323)

Created: 2026-12-12 · Lane 1937-E · Issue: developing-today/code#22381 · Inventory: IDEA-0323
Sources: `pkgs/id/book/research/current-issue-map.md`; live label audit run by this lane
against the `developing-today/code` open-issue set on 2026-12-12.

## Problem

Open issues carry labels on two axes that must never disagree:

- **Queue axis** (`queue/*`): `queue/queued`, `queue/claimed`, `queue/in-progress`,
  `queue/blocked`, `queue/parked`, `queue/needs-review` — where the item sits for
  lane pickup.
- **Status axis** (`status/*`): `status/queued`, `status/blocked`, `status/parked`,
  `status/ready`, `status/needs-triage`, `status/in-progress`, and the legacy
  colon forms (`status:blocked`, `status:done`, …) that duplicate slash forms.

A contradiction is any open issue whose two axes assert incompatible states —
the inventory statement's example is `queue/queued` together with
`status/blocked` — or that carries two labels on the same axis. Contradictions
break lane claiming accuracy: a lane scanning the queue sees "queued" while the
status axis says the item cannot move.

## Reconciliation rules (the decision this slice lands)

1. **One label per axis.** An open issue carries at most one `queue/*` and one
   `status/*` label. A second label on either axis is removed, keeping the one
   that matches the issue's newest agent note / comment evidence.
2. **Blocked wins over queued.** `status/blocked` (or `queue/blocked`) beats any
   queued label on the other axis: the queued label is removed and the queue
   axis is set to `queue/blocked`. An item with a live blocker must never
   present as pickup-ready.
3. **Claimed/in-progress wins over queued.** A live claim (agent note or PR
   reference newer than 24 h) removes `queue/queued`; the queue axis becomes
   `queue/claimed` or `queue/in-progress` respectively.
4. **Parked wins over queued.** A parked item (dated wake / not-before) loses
   `queue/queued` in favour of `queue/parked`.
5. **Slash forms are canonical.** Legacy colon forms (`status:blocked`,
   `status:done`) are migrated to the slash form on contact and never applied.
6. **Evidence before relabel.** No label is changed on inference alone: the
   reconciler cites the comment, PR, or blocker that justifies the surviving
   label, in an agent note on the issue.

## Audit performed by this lane (2026-12-12, live, via fleet gh GraphQL search)

Queries run against open issues in `developing-today/code`:

| Combination                          | Result                                   |
| ------------------------------------ | ---------------------------------------- |
| `queue/queued` + `status/blocked`    | **4 issues: #9489, #9441, #9133, #9109** |
| `queue/queued` + `queue/blocked`     | 0                                        |
| `queue/claimed` + `queue/queued`     | 0                                        |
| `queue/in-progress` + `queue/queued` | 0                                        |

The four hits are exactly the contradiction class named in the issue. Under
rule 2 each keeps `status/blocked`, loses `queue/queued`, and gains
`queue/blocked`; the relabels are applied with an evidence note per issue.
Further combinations (`queue/parked` mixes, `status/queued` duplication) were
queued for the same audit pass; any additional hits reconcile under the same
rules and are recorded on #22381.

## Verification

- The audit queries above are re-runnable verbatim; a clean pass is every
  combination returning 0.
- The inventory entry IDEA-0323 is updated in the same PR as this document.

## Remaining work (issue stays open for it)

- Sweep the long tail of legacy colon-form labels (rule 5) across the full
  open set, and re-run this audit on the next hygiene pass.
