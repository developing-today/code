# Spec: Planned-Maintenance Primary Handoff and Hard/Soft Placement Constraints

Follow-up to issue #27187, beside the Shard Manager (SOSP 2021)
supplement in this directory. This spec states the handoff sequence
and the placement-constraint semantics precisely enough to implement
against in a distributed shard service. Divergence check 2026-12-24:
code search found no shard-manager or placement-solver implementation
in this repo; this spec binds the first one.

## 1. Terms

- A shard has exactly one primary replica at a time and zero or more
  secondaries. Only the primary accepts writes.
- P_old is the current primary; P_new is the designated successor.
  A handoff is planned (maintenance, rebalance, drain), as opposed
  to failover after an unplanned loss, which is a different protocol
  with weaker guarantees and must not reuse these states silently.
- The control plane owns placement and handoff orchestration. Data
  plane nodes execute; they do not decide.
- Planned maintenance (container drain, kernel update, hardware
  repair) is roughly three orders of magnitude more frequent than
  unplanned failure in the Shard Manager deployment. The handoff
  path is therefore the common path and is tested like one.

## 2. Handoff states and sequence

The handoff is a state machine. Each transition is recorded durably
by the control plane before it is acted on, so a control-plane crash
resumes from the recorded state instead of guessing.

1. STEADY: P_old is primary, accepting direct client writes.
2. PREPARE: control plane notifies P_new to load shard state and
   reach a caught-up replica position. P_new must acknowledge a
   specific log position; "ready" without a position is not an
   acknowledgement. If P_new cannot catch up within the handoff
   deadline, abort to STEADY with P_old still primary.
3. FORWARDING: control plane instructs P_old to forward incoming
   write requests to P_new instead of applying them. P_old keeps
   accepting connections so in-flight clients see no error; ordering
   is preserved because P_old forwards in arrival order and applies
   nothing locally after the forwarding point. The forwarding point
   is a log position, recorded by both sides.
4. PROMOTED: P_new is the official primary. It accepts forwarded
   writes and direct writes. P_old must now refuse or forward any
   write it receives; it must never apply one. Fencing is by epoch:
   every write carries the primary epoch, and replicas reject writes
   from an older epoch.
5. NOTIFIED: service discovery publishes P_new; clients (via the
   routing library) stop sending to P_old. Notification is
   eventually consistent by design -- correctness during the window
   comes from FORWARDING and epoch fencing, not from client speed.
6. DRAINED: P_old has no in-flight forwarded writes outstanding and
   drops the shard. Secondaries are left in place where possible;
   a primary handoff must not trigger a full replica rebuild.

Abort rules: before PROMOTED, abort returns to STEADY (P_old resumes
applying writes; P_new discards forwarded-but-unpromoted state past
the forwarding point). After PROMOTED there is no abort, only a new
handoff in the other direction. Any implementation that allows
P_old to apply writes after PROMOTED has two primaries, whatever
its state names say.

Zero-drop criterion: a write acknowledged to a client at any point
in the sequence is applied exactly once by the eventual primary.
Writes not yet acknowledged may be retried by the client against
P_new; idempotency keys or epoch-scoped deduplication must make the
retry safe.

## 3. Hard placement constraints

Hard constraints are invariants. The solver must never produce a
placement that violates one, including transiently during moves:

- Replica count: each shard keeps its configured number of replicas
  (counting a draining replica only until its replacement is
  caught up, per section 2 PREPARE semantics).
- Fault-domain separation: replicas of one shard sit in distinct
  fault domains at the configured granularity (host, rack, zone,
  region). Two replicas in one domain is a violation even if the
  count is satisfied.
- Capacity: a node never exceeds its hard capacity (memory, disk,
  shard count) in any intermediate placement.
- Eligibility: shards only land on nodes that satisfy version,
  hardware, and data-residency requirements for that shard.
- Availability during maintenance: a planned drain must not reduce
  a shard below its minimum serving replicas at any point; the
  drain waits for replacement capacity instead of proceeding.

If no placement satisfies all hard constraints, the solver reports
infeasibility with the binding constraints named. It does not relax
a hard constraint to produce an answer.

## 4. Soft goals, in priority order

Soft goals are optimized, in an explicit priority order recorded in
the placement specification -- not in solver code, where reordering
them would be invisible. The Shard Manager set, as the default
order to argue with:

1. Maintenance avoidance: move shards off nodes scheduled for
   maintenance before the drain deadline, using section 2 handoffs.
2. Fault-domain and region spread beyond the hard minimum.
3. Parallel failover readiness: a single node loss should not
   require more simultaneous promotions than the system can perform
   inside its availability budget.
4. Load balance, global then regional: balance the resource that is
   actually scarce for the application (requests, bytes, CPU),
   named per application, not a generic count.
5. Utilization: pack to leave headroom where growth is expected;
   do not pack to 100% and convert the next spike into an outage.
6. Move minimization: prefer placements close to the current one;
   every move is load, risk, and cache loss. A marginally better
   placement that moves everything is worse.

The solver (local search in Shard Manager's ReBalancer) runs
continuously and emits bounded move batches, not wholesale
replacements. Each batch is checked against section 3 before
execution and re-checked at execution time, because the world moves
while the solver thinks.

## 5. Verification obligations

- Handoff drill: kill the control plane at each state in section 2
  and show resume-or-abort with zero acknowledged-write loss.
- Fencing test: a partitioned P_old past PROMOTED cannot get a
  write applied anywhere; epoch rejection is demonstrated, not
  asserted.
- Solver tests: infeasible inputs produce named infeasibility;
  feasible inputs never violate a hard constraint in any emitted
  intermediate placement.
- Maintenance game day: drain a node under load and measure dropped
  writes (target zero) and time-to-drained against the deadline the
  soft-goal ordering assumes.

Author: Felix lane BZ, 2026-12-24. Refs #27187, #21513, #18437,
#20785.
