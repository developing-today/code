# Reference — HotStuff safety (safeNode, three-chain commit) vs liveness (Pacemaker) (#24852)

- Date: 2026-12-16 (lane 4)
- Issue: developing-today/code#24852 — "Document HotStuff safeNode locking
  and Pacemaker view-synchronization requirements for linear BFT".
- Source: Yin, Malkhi, Reiter, Gueta, Abraham, _HotStuff: BFT Consensus
  with Linearity and Responsiveness_ (PODC 2019), Basic HotStuff (Algorithm
  2), Chained HotStuff (Algorithm 3), event-driven HotStuff with the
  Pacemaker (Algorithms 4 and 5). The issue cites a source supplement at
  `doc/20261213071902_research_supplement-hotstuff-bft-linear-view-change-chained-pipelining/README.md`.
  That path does not exist on main (checked 2026-12-16 with
  `git ls-tree -r origin/main doc | grep -i hotstuff`, which returned
  nothing), so this record restates the paper directly.
- Companion: [Byzantine committee sizing (3f + 1) and checkpointing bounds
  (#24810)](../20261213134500_guidelines_byzantine-committee-sizing/README.md),
  which gives the N = 3f + 1 / 2f + 1 quorum arithmetic used below.
- Refs #21513, #18437, #20785.

## Intent

Write down, as requirements a module author must meet, what any
HotStuff-derived consensus module in this repository has to do for
**safety** and, separately, for **liveness**. Each requirement carries a
label naming the property it protects. Safety requirements are
labelled `S-n` and liveness requirements `L-n`. The main rule this record
sets is that **no liveness mechanism may ever be able to break safety**.

## Where this applies today

No first-party HotStuff, PBFT or other BFT consensus module exists in
the repository today. A search of `pkgs/`, `doc/` and `planning/` on main
for `hotstuff`, `quorum certificate` and `bft` finds only research notes
and the #24810 guidelines. These requirements bind the **first** such
module, whether it lives in `pkgs/id` (world or namespace committees),
`pkgs/fleet`, or a vendored crate wrapped by first-party code. Any
first-party wrapper around a third-party HotStuff library must show,
in its design record, where the library meets each requirement below.

## Terms

- `n = 3f + 1` replicas, at most `f` Byzantine. A **quorum** is `n − f =
2f + 1`. Two quorums share at least `f + 1` replicas, so at least one
  honest replica (#24810 §1).
- A **block** (node) carries a parent link, a height, a view number, and
  `justify`, the QC for an earlier block.
- A **QC** (quorum certificate) is `2f + 1` votes for the same `(view,
block)`. With threshold signatures it is one constant-size signature,
  which keeps a view change linear.
- **One-chain, two-chain, three-chain:** a block `b*` whose `justify`
  certifies `b''`, whose `justify` certifies `b'`, whose `justify`
  certifies `b`. The chain is **direct** when each certified block is the
  parent of the next (`b''.parent = b'` and `b'.parent = b`).
- `vheight`: the height of the last block this replica voted for.
- `b_lock`: the locked block. `qc_high`: the highest QC this replica has
  seen. `b_exec`: the last committed block.

## Safety requirements (hold with no timing assumption)

Safety means no two honest replicas commit conflicting blocks. It must
hold under full asynchrony, with arbitrary message delay and any number
of leader failures.

- **S-1 Vote once per height.** A replica votes for a proposal `b_new`
  only when `b_new.height > vheight`, and then sets `vheight :=
b_new.height` **before** it sends the vote. _Protects safety._ Without
  it, one honest replica can contribute to two conflicting QCs at the same
  height.
- **S-2 The safeNode predicate gates every vote.** Before voting for
  `b_new`, a replica checks
  `safeNode(b_new, qc) = (b_new extends b_lock) ∨ (qc.node.height > b_lock.height)`,
  where `qc = b_new.justify`.
  _Protects safety as a whole._ The first disjunct is the safety rule
  proper. The second is the liveness escape (see L-4), and it is safe
  only because `qc` is a valid QC (S-5). A QC for a block higher than
  `b_lock` proves that `2f + 1` replicas voted for it, so no conflicting
  block below it can have been committed. An implementation may not
  weaken either disjunct, for example by accepting `qc.node.height ≥
b_lock.height` or by skipping the predicate for the current leader.
- **S-3 Lock on a two-chain.** On receiving a proposal `b*` whose
  `justify` forms the chain `b* → b'' → b'`, a replica updates `qc_high`
  from `b*.justify` and sets `b_lock := b'` when `b'.height >
b_lock.height`. The lock only moves forward. _Protects safety:_ the
  lock is what prevents an honest replica from later voting for a fork
  that would conflict with a block that might already be committed.
- **S-4 Commit only on a direct three-chain.** A replica commits `b`
  only when `b* → b'' → b' → b` is a three-chain **and** it is direct
  (`b''.parent = b'`, `b'.parent = b`). A three-chain with a gap (a
  failed view between links) updates locks under S-3 but commits
  nothing. _Protects safety._ Committing on two links, or on a chain
  with gaps, lets an honest replica commit a block that a later view's
  locked replicas never saw, which can lead to a conflicting commit.
- **S-5 Verify every QC before using it.** A QC must hold `2f + 1`
  distinct valid signatures from current committee members over the
  exact `(type, view, block hash)` it claims. A threshold signature must
  verify under the committee's group key. A QC that fails verification
  is dropped. It never updates `qc_high`, `b_lock` or `vheight`.
  _Protects safety._ S-2's escape disjunct and S-3's lock are only as
  sound as the QCs they read.
- **S-6 Commit ancestors in order.** Committing `b` commits every
  uncommitted ancestor of `b`, oldest first, exactly once, then sets
  `b_exec := b`. _Protects safety (state-machine agreement):_ replicas
  apply the same sequence, not merely the same latest block.
- **S-7 Persist safety state before acting on it.** `vheight`, `b_lock`
  and `b_exec` are written durably before the vote or commit that
  depends on them leaves the replica. After a crash, the replica
  restores them before it votes again. _Protects safety under
  crash-recovery._ A replica that forgets `vheight` can vote twice at a
  height, which is S-1 broken by a restart.
- **S-8 Committee membership is fixed per view.** The set of `n` keys
  that S-5 accepts is determined by the view (or epoch) being verified,
  never by the local clock or by Pacemaker state. Reconfiguration is
  itself a committed command. _Protects safety:_ quorum intersection
  only holds within one membership.

## Liveness requirements (hold after GST, under partial synchrony)

Liveness means that after the global stabilization time (GST), when
message delay is bounded by an unknown `Δ`, honest proposals keep getting
committed. These are the Pacemaker's job.

- **L-1 Deterministic leader per view.** `leader(view)` is a pure
  function of the view number and the committee, such as round-robin,
  known to every replica. _Protects liveness:_ after GST every honest
  replica sends its NEW-VIEW to the same leader. Rotating leaders also
  bounds how long a Byzantine leader can stall progress (at most `f`
  consecutive bad views).
- **L-2 NEW-VIEW carries `qc_high`.** On entering a view, by timeout or
  by seeing progress, a replica sends `NEW-VIEW(view, qc_high)` to
  `leader(view)`. The leader waits for `n − f` NEW-VIEW messages and
  proposes on the highest QC among them. _Protects liveness:_ the leader
  learns a QC at least as high as any honest replica's lock, so its
  proposal passes S-2 at every honest replica (with L-4).
- **L-3 Exponential timeout backoff.** Each replica holds a view timer.
  When a view ends without progress, the next view's timeout doubles,
  up to a configured ceiling. The ceiling must be comfortably larger than
  the time a direct three-chain takes at the deployment's worst expected
  network delay, or a slow-but-honest network never completes a view.
  A commit resets the backoff
  to the base timeout. _Protects liveness:_ before `Δ` is known, doubling
  guarantees that after GST some view lasts long enough for an honest
  leader to complete a direct three-chain.
- **L-4 Leaders extend the highest QC.** An honest leader proposes a
  block whose `justify` is `qc_high` and whose parent is
  `qc_high.node`. _Protects liveness:_ it is what makes S-2's second
  disjunct apply when a replica is locked on a block the leader's chain
  does not extend. The escape lets replicas unlock without waiting on
  the old leader.
- **L-5 View synchronization.** Honest replicas must eventually overlap
  in the same view for long enough. This means:
  - a replica that sees a valid QC (or a timeout certificate, if the
    module uses them) for a higher view jumps to that view at once
    instead of waiting out its own timer;
  - a view advances only on a QC for the current view or on the local
    timeout, never on an unverified claim of a higher view;
  - after GST, the gap between the first and last honest replica
    entering a view is bounded by `O(Δ)`.
    _Protects liveness._ A module that uses timeout certificates (`2f + 1`
    signed timeouts, as in LibraBFT and DiemBFT) must verify them exactly
    like QCs (S-5). Advancing on an unverified "higher view" message would
    let one Byzantine replica push honest replicas forward indefinitely.
- **L-6 Optimistic responsiveness.** After GST with an honest leader,
  the leader proceeds as soon as it holds `n − f` NEW-VIEW messages (and
  each phase as soon as it holds `n − f` votes), not after waiting a
  fixed `Δ`. _Protects liveness (latency):_ progress then runs at actual
  network speed. This is the property that sets HotStuff apart from
  Tendermint- or Casper-style protocols that wait out `Δ`.
- **L-7 Pipelining does not change the rules.** In chained HotStuff each
  new block's `justify` doubles as the next phase for its ancestors. A
  pipelined implementation still applies S-1 to S-4 per block. Only the
  message schedule changes. _Protects liveness (throughput)_, and is
  bounded by safety: a pipelining shortcut that skips S-2 for "the
  current leader's chain" violates S-2.

## The separation rule

- **Pacemaker state never feeds safety decisions.** The Pacemaker owns
  the current view, timers, backoff and leader choice. The safety module
  owns `vheight`, `b_lock`, `b_exec` and QC verification, and decides
  every vote and commit from S-1 to S-8 alone. The Pacemaker may ask
  "may I vote for this?" and may hand the safety module a QC. It may
  never write `vheight`, `b_lock` or `b_exec`, never skip safeNode, and
  never mark anything committed.
- **Consequence:** a bug, misconfiguration or adversary in the Pacemaker
  (wrong timeout, wrong leader function, clock skew, forged view jumps)
  can cost liveness but must not be able to cost safety. A design record
  for a module must name the type or crate boundary that enforces this,
  such as the safety module being a separate struct with no Pacemaker
  dependency, persisted per S-7.
- **Timing is liveness-only.** No safety requirement above mentions a
  timer, a clock or `Δ`. A proposed change that adds one to S-1 to S-8 is
  a design error and must be rejected in review.

## Complexity budget (why HotStuff here instead of PBFT)

- With threshold signatures, a view change costs O(n) authenticators,
  because the new leader forwards one QC instead of PBFT's O(n²)
  view-change proofs. Rotating the leader every view is therefore cheap.
- Normal case per decision: three phases of O(n) votes to the leader
  and O(n) broadcasts. In chained mode this is amortized to about one
  phase per block. Compare #24810 §2, where PBFT's prepare and commit
  cost O(n²) messages per batch.
- The cost is latency: committing takes a direct three-chain (three
  rounds after the proposal), one more round than PBFT. A module that
  needs two-round commit must choose another protocol and justify it,
  not shorten S-4.

## Plan

1. Land this record and link it from `doc/README.md` next to #24810.
2. When the first BFT consensus module is designed, its design record
   lists S-1 to S-8 and L-1 to L-7 with the code location that meets
   each one, and names the boundary required by the separation rule.

## Verified when

- This record exists with every requirement labelled by the property it
  protects (S-n for safety, L-n for liveness), and safety and liveness are
  stated in separate sections. Checked by reading this file against the
  issue's three acceptance criteria.
- For the first consensus module: its tests include (a) a replica
  refusing to vote twice at one height across a restart (S-1, S-7);
  (b) a replica locked on `b'` refusing a conflicting proposal whose QC
  is not higher than the lock, and accepting one whose QC is (S-2);
  (c) a three-chain with a gap committing nothing (S-4); (d) a forged or
  under-quorum QC changing no safety state (S-5); and (e) a Pacemaker
  given an adversarial timeout schedule producing no conflicting commits
  under a randomized network simulation, while still committing once
  delays settle (separation rule, L-3, L-5).
