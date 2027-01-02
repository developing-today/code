# Raft reconfiguration safety & learner promotion runbook

- Created: 2026-12-13
- Last modified: 2026-12-13
- Revision: 1
- Status: living doc
- Issue: developing-today/code#25038
- Source supplement: `doc/20261213124703_research_supplement-raft-joint-consensus-single-server-membership-changes/README.md`
  (batch 21513-b110, Track A follow-up; see also #21513, #18437, #20785)

## Purpose

Specify how a Raft cluster changes membership — adding a learner,
promoting it, resizing, and removing servers — so that no sequence of
steps can ever produce two disjoint majorities able to elect leaders
in the same term or commit conflicting entries. Every membership
change in a consensus-backed service in this repo follows this
runbook; ad-hoc membership edits outside it are not permitted.

## Safety invariants (must hold before, during, and after every step)

1. **One change in flight.** At most one membership change is
   uncommitted at any time. The next change is proposed only after
   the previous configuration entry is committed (applied by a
   majority of the _current_ configuration) and observed applied by
   the operator.
2. **Quorum intersection.** Every pair of configurations that can
   coexist during a transition must have intersecting majorities.
   Single-server changes and joint consensus (below) both preserve
   this; arbitrary multi-server swaps in one step do not and are
   forbidden.
3. **Learners never vote.** A non-voting learner counts toward no
   quorum, cannot become leader, and does not affect availability
   calculations until promoted.
4. **Leader completeness.** A server is eligible for promotion only
   when its log contains every committed entry the leader has
   committed; promotion of a lagging replica is a safety bug, not an
   availability shortcut.
5. **No step depends on a down majority.** If the current
   configuration has lost quorum, membership changes stop. Recovery
   is a disaster procedure, not a reconfiguration; do not "fix" a
   quorum loss by editing membership.

## Procedure A — add a replica (learner catch-up, then promote)

1. Add the new server as a **non-voting learner**. The leader streams
   the log (snapshot first if the learner is empty or far behind).
2. Wait for catch-up: the learner's match index reaches the leader's
   commit index, and stays within a small lag bound for a full
   observation window. Record the learner's applied index and the
   leader's commit index in the change ticket.
3. Promote with a **single-server change** (Procedure B) or, if other
   changes are bundled, a **joint-consensus change** (Procedure C).
4. Verify: the new voter appears in the committed configuration, the
   cluster still elects and commits a test entry, and quorum size is
   the intended one.

## Procedure B — single-server membership change (default)

Use for adding one voter, removing one voter, or replacing one voter
(one-out, one-in as two sequential steps).

1. Preconditions: invariants 1–5 hold; the configuration entry for
   any prior change is committed; a leader is established.
2. Propose the configuration change entry for exactly one server
   added or removed.
3. Wait for the entry to commit under the **new** configuration's
   majority (commitment of a config entry is decided by the new
   configuration once appended, per Raft §4.1/§6 of the dissertation
   formulation used by this codebase's supplements).
4. If the leader itself is removed, it steps down after the entry
   commits; verify a new leader is elected from the new
   configuration.
5. Only then propose any further change.

## Procedure C — joint consensus (multi-server change)

Use when several servers must change atomically (e.g. full hardware
refresh, moving a cluster across hosts).

1. Propose the joint configuration **C_old,new**: the union of the
   old and new voter sets. An entry is committed in joint consensus
   only when majorities of **both** C_old and C_new have it.
2. Wait for the C_old,new entry to commit. While in joint consensus,
   elections and commitment both require majorities of both
   configurations — this is what preserves quorum intersection
   across the transition.
3. Propose the final configuration **C_new** as a normal entry; wait
   for it to commit (decided under C_old,new rules, since that is
   the configuration in force when C_new is appended).
4. Servers in C_old but not C_new may then be shut down. Verify the
   committed configuration equals C_new exactly.

Never skip step 1 by proposing C_new directly from C_old when the
two configurations' majorities could be disjoint — that is the
disjoint-majority failure this runbook exists to prevent.

## Procedure D — remove a server

1. If the server is a learner, removal is a single config entry; no
   quorum impact.
2. If it is a voter, use Procedure B (one removal at a time).
3. A removed voter that is still running must be fenced from the
   cluster (it will disrupt elections with higher-term requests);
   shut it down or isolate it in the same change window.

## Abort and rollback

- Before the config entry commits, an aborted change is simply
  abandoned: the entry may still commit later, so the operator must
  watch until the entry is either committed or superseded by a
  newer committed configuration before declaring the abort complete.
- After a C_old,new entry commits but before C_new is proposed,
  rollback is a new change back to C_old, itself proposed and
  committed under joint-consensus rules. There is no "undo" that
  skips commitment.
- A change that will not commit (lost quorum mid-change) is a stop
  condition under invariant 5: freeze, page the operator, and follow
  the disaster-recovery procedure for the owning service.

## Verification checklist (attach to every change ticket)

- [ ] Prior configuration entry committed and applied (invariant 1).
- [ ] Learner catch-up evidence recorded, if promoting (Procedure A).
- [ ] Change type used: single-server / joint consensus (circle one),
      with a note if joint consensus was required and why.
- [ ] New configuration committed; `configuration` read-back matches
      the intended voter/learner sets exactly.
- [ ] Test entry committed by the new configuration; leader election
      observed healthy after the change.
- [ ] Removed servers shut down or fenced (Procedure D).

## References

- Issue #25038 and its source supplement (path above).
- Raft dissertation, §4.1 (cluster membership changes), §6 —
  single-server changes and joint consensus as specified there are
  the model for Procedures B and C.

## Scheduled CI and fleet schedule registry

This living runbook does not define its own cron trigger or systemd timer. Repository-wide documentation and build validation workflows that cover `doc/living/` and consensus-backed packages are tracked in Surface 4 of the canonical [Fleet Schedule Registry](../fleet-schedule-registry.md):

- [`fleet-docs.yml`](../../.github/workflows/fleet-docs.yml) — triggered on `push` to `main`, scheduled daily at `17 7 * * *` (07:17 UTC), and `workflow_dispatch`.
- [`code-book-docs.yml`](../../.github/workflows/code-book-docs.yml) — triggered on `push` to `main`, scheduled daily at `17 7 * * *` (07:17 UTC), and `workflow_dispatch`.
- [`nix-ci.yml`](../../.github/workflows/nix-ci.yml) — scheduled daily at `17 8 * * *` (08:17 UTC), and `workflow_dispatch`.
