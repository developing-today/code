# Shared backend lifecycle

The private `hostedWorld` host starts with the opt-in `counter` platform
service. Each backend/shard is attached to one admitted instance in the
[shared capacity pool](backend-capacity.md). Clients have no storage handle,
clock, capacity control or executor selection. This stage has no public
route, guest uploader, tunnel, production alarm binding or live service.

## Host contract

The operator supplies current authorization, admitted manifests and
reviewed intervals. Only the operator installs, pauses, resumes, cancels
a schedule or revokes a version. Use the current generation for each
change. A version identifies the immutable full manifest. The trusted
resolver must pin the publisher, exact executable, ABI, state codec,
budget, tick policy, interval review and allowed client and backend
artifacts. Never infer server authority from permission to open a client.
The simulation executor accepts only the admitted state codec. An older
still-admitted version can replace a newer version with compatible state.
The checkpoint follows the world through both directions of rollout.

`turn` resolves a current authenticated principal. A player joins an
explicitly listed client, acknowledges any disclosed effects at the exact
version, then sends monotonically sequenced inputs. Backend callers have
a separate kind and allowlist and must also have current call authority.
The private actor records each calling artifact. A repeated input with
the same sequence and payload digest returns its original turn reference.
Different bytes, a skipped sequence, missing authority and stale results
are refused. No raw input goes into the audit or replay ledger.

The trusted operator sets `clientLeaseMs` between one second and one hour.
The private host defaults to five minutes. A successful player join, input
or view starts a lease for that account and client artifact on that shard.
A returning authenticated client can join again. Explicit leave ends the
lease immediately. Retries of committed inputs, pure catch-up chunks,
alarms, other shards and backend callers never extend an idle lease.

On the next request, expired clients stop counting toward the 128-seat
limit and the freeze policy. An abandoned input gives up its reserved
place without applying its bytes. The next committed turn records the
expiry without publishing account identities. No extra timer wakes the
world. Persisted deadlines survive restarts. Earlier checkpoints without
client deadlines require a fresh join, preserving the model and input
sequences. A worker reply that outlives the lease is metered and discarded.
These slots are separate from the pool's shorter, deduplicated accounting
pulses. A retained seat cannot earn additional activity credits by itself.

The actor reserves one bounded turn before execution. Its one in-flight
sequence prevents simultaneous use of a slot. A stopped or crashed
executor incurs the full reservation and preserves the previous state.
A trusted host must prove the worker stopped before manually settling a
reservation left pending across process loss. Current authorization,
version and durable predecessor are checked again when committing the
checkpoint and caller sequence together.

## Idle policy

A world without an interval has no timer. The `pure` model advances at
most `maxSteps` on one request. Retry a catch-up result with the same
input until caught up. Intermediate chunks carry no input or interval
effects. Only the final chunk can deliver the waiting input. The
`freeze` model skips elapsed time while empty. In both cases the
checkpoint, simulated time and last active time are distinct.

An accepted interval is at least one second, at most a day, and requires
an independent host review on every resolution. A wake carries the exact
version, generation and deadline. Early, duplicate and superseded wakes
perform no work. The host coalesces missed periods into one current wake,
then schedules from the current time. Cancellation persists through a
pause, resume and restart. An explicit new installation creates a new
schedule. The test operator exercises both edge and operator placement without
routing real traffic.

This adapter owns scheduling above the function boundary described in
`pkgs/id/crates/id-worlds/src/world_function_host.rs`. Its initial service
implements the platform counter transition directly. It does not evaluate
publisher code or replace the native host's per-function sandbox.

## Alarm ownership

`backendAlarms` owns the single alarm for a private pool actor. Its host
supplies an authenticated resolver for each pinned instance. Install
and control through `change`, reconcile through `startup` after recovery,
and delegate the actor alarm to `alarm`. A durable fallback is armed
before a deadline-changing operation. Committed world records determine
the next wake. The actor ignores revoked, paused and cancelled schedules.

An alarm processes a bounded batch of due worlds, yielding between
batches. One committed pure catch-up chunk consumes a complete review
interval, including when several chunks remain. Reviewers should choose
a chunk size that can cover the desired interval. A slower model needs
player-driven catch-up or a freeze policy. A stalled worker retains its
checkpoint and incurs a bounded retry delay. Failed or unavailable
worlds back off independently. The retry record includes version,
generation and deadline, so a stale retry cannot delay a new schedule.

The workerd test waits for an actual private SQLite actor alarm and
checks that cancellation clears it. Deterministic tests cover scheduler
restart, failed arming, delayed recovery and two-shard fairness.

## Scoped server calls

The private host resolves the authenticated backend principal from its
transport. It separately supplies a current `link(actor)` grant for one
`id.backend.call/v1` input operation. A client-provided route, role or
grant cannot substitute for this lookup. The grant records the actor,
decision ID, expiry, byte limit and both admitted endpoints. Each
endpoint identifies the backend, shard, instance, exact version and
installation generation.

The operator checks the source world's current state and artifact,
the target's admitted caller allowlist, the exact endpoints and both
invocation and receipt permissions. The same checks run after execution
before the checkpoint can commit. The private audit records the grant ID,
caller artifact, source version and generation alongside the destination
version and generation. Renewing a grant leaves the caller's replay
sequence intact. Backend inputs never count as a human activity pulse.

The workerd test uses the same operator custody store for edge and
operator-managed placements. The transport adapter must authenticate
each origin independently and map it to the approved principal. No test
establishes a tunnel, delegates a network capability to a guest or
changes the existing graph and peer transport implementation.

## Input ordering across catch-up chunks

The first committed catch-up chunk for a player or backend input reserves
that input's position and original simulation time. The actor persists
the caller commitment, sequence, payload digest and deadline alongside
the checkpoint. A retry must repeat the same authenticated input. Later
inputs and alarms receive backpressure while the reservation is active.
Only the last chunk applies the input. The inspected state exposes a
waiting flag without the pending payload or caller commitment.

A caller leaving the world releases its position. Pause, revocation and
replacement also clear a pending position. To prevent an abandoned input
from indefinitely delaying other users, the private host defaults to a
30-second retry lease, configurable up to five minutes. A retry never
extends it. A stricter policy after restart may shorten the deadline,
measured from the original input time. Both player and backend replies must
arrive before expiry, including the final catch-up chunk. Late work is
metered but cannot advance the checkpoint or consume the input sequence.
The caller can submit the still-unused sequence as a new request.

## Private execution regions

A capacity slot may also specify a fixed `region` token. This is the
operator's placement label for an executor. It is independent of the
logical shard, the publisher and any player location. Leave it absent on
existing unscoped installations. Changing a region requires the same
drained roster migration as moving any other slot. A caller cannot select
a region and a regional move never resets an entitlement.

For a regional slot the trusted world authority supplies
`region(instance)` from its current deployment roster. Its answer must
agree with the policy and stored world before execution and before
accepting a worker result. An authorized operator may still pause,
cancel or revoke a world when a placement becomes unavailable. Both ends of a backend call must name
their exact regions. The operator-only inspection includes the placement.
The aggregate report, player replies and views omit it.

Pass the local `edgeRegion` to `placedExecutor`. For remote placements,
`route(action, scope)` receives the pinned region and must return that
region with its authenticated binding. Configure the receiving
`backendOperator` with its own trusted `region`. A mismatch refuses the
transition or drain, with no fallback. The private service-binding tests
exercise these logical placement checks. Physical placement and gateway
authentication remain the operator's responsibility.

## Private execution placement

Use `placedExecutor` as the world's executor for an operator-backed slot.
The pool supplies `edge` or `operator`, the instance, shard and unique
reservation sequence. Edge execution stays local. Operator execution
sends one bounded transition to the configured private Fetcher. A failed
remote call cannot fall back to local execution. The host resolves an
authenticated binding and stable, opaque placement grant for each exact
version and target. Keep the grant and its sequence store stable across
restarts. Replacing a binding requires draining its outstanding work first.

The receiver uses `backendOperator` behind an authenticated channel.
Supply the sender from the trusted service binding or authenticated tunnel
gateway, independently of request parameters. The receiver authorizes
the exact scope and resolves its own current manifest and executable.
Both sides bind a turn to the grant, instance, shard, installation generation,
version, capacity sequence, manifest digest and exact transition digest.
Digests correlate messages. The channel authenticates its endpoints.
Never expose this receiver as a public origin or provide a Fetcher to
the guest. The private transport carries the checkpoint and current event,
so keep request bodies out of logs and only use authorized operator hosts.

The controller retains player and backend call authority, SQL checkpoints,
replay order and pooled limits. The remote endpoint keeps one high-water
mark per admitted slot. It retains neither input text nor the new state.
A completed transition charges at least the serialized round trip. A
missing, late, oversized or mismatched response leaves the full reservation
pending across restart and accounting windows. Other slots share that
charge. Invoke `drain(instance)` through an independently authorized
operator action. A drain arriving before a delayed request fences that
sequence permanently. A busy executor stays fenced until it finishes.
If the operator process died, supply `stopped(ticket)` only with independent
proof that this exact execution was terminated. Losing a connection or
waiting for the deadline is insufficient. A successful drain retains the
full cost without advancing the world or the caller's sequence.

The private workerd tests cross a Miniflare service binding into a separate
host with its own SQLite receipts. The [Checklist backend proof](backend-admission.md)
also sends the real isolated model across that boundary and compares its
recovered checkpoint and user-visible view against continuous execution.
No production route, tunnel configuration or credential is installed.
