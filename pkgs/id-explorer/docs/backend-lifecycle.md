# Shared backend lifecycle

The private `hostedWorld` host starts with the opt-in `counter` platform
service. Each backend/shard is attached to one admitted instance in the
[shared capacity pool](backend-capacity.md). Clients have no storage handle,
clock, capacity control or executor selection. This stage has no public
route, guest uploader, tunnel, alarm binding or live service.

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
schedule. The test operator drives deadlines deterministically and
exercises both edge and operator placement without routing real traffic.

This adapter owns scheduling above the function boundary described in
`pkgs/id/crates/id-worlds/src/world_function_host.rs`. Its initial service
implements the platform counter transition directly. It does not evaluate
publisher code or replace the native host's per-function sandbox.
