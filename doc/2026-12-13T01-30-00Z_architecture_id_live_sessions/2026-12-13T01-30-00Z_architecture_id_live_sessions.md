# Live Roc apps on ID

## Timing and ownership

The host owns elapsed time and the guest owns world state. A rendering callback
may run zero or several fixed simulation steps. A long suspension stops at a
small catch-up budget. An input source replaces a short held-button mask and
a fast primary tap stays latched until consumed. Releasing a control does not
depend on a platform's key repeat interval. A paused local app restarts its
clock, while a connected app releases its inputs and follows the shared clock.

The portable `id-live` package exposes integer cadence, edge, sequence and
interpolation functions for any platform. Driftline exercises a 25 Hz game
guest in the kit. Its browser adapters draw at display cadence. The native
ID world can explicitly permit a 40 ms clock with `--world-min-tick-ms 40`.
The default stays 1000 ms. The operator still has to grant the clock capability.
Only participant zero supplies elapsed simulation steps. A native participant
can send controls for its own pilot.

## Control and state channels

The two-seat host accepts versioned, sequenced full masks. A seat is bound to
the connection. Neither position, seat, wall time nor score comes from a
player. A modular half-range comparison drops stale packets. Input times out
and seat departure clears its state. A complete authoritative frame replaces
the previous view. Rendering interpolates coordinates of stable objects and
never writes back display coordinates. A rematch starts after all remaining
players request one. These semantics cover short cooperative sessions.
A replay or durable game would also need a seed, event log and checkpoint policy.

Solo uses an in-memory guest and no transport. Same-browser pairing and
explicit Iroh invitations use the same protocol, with the inviting browser
as authority. Iroh uses the existing isolated browser worker and relay
allowlist. Its invite differs from a native ID world capability. Losing
the host ends the session. There is no automatic fallback that uploads a
private session to the public service.

The public Launchpad Worker forwards same-origin WebSocket upgrades to a
dedicated room object in the existing STORE namespace. Only the room key
and protocol metadata cross that boundary. The server runs a release-pinned
Wasm guest. Each occupied room has a bounded two-seat fanout and one timer.
It waits for a partner before starting, expires silent clients, and destroys
the session on last departure. Rooms have high-entropy bearer links. The
link confers play access and is not proof of identity. No room history,
invites or participant credentials are written into public graph objects.
Ephemeral state does not survive eviction or deployment.

## Verification

Check pure functions from an importing package, compare the same commands on
two independent guests, vary callback cadence, test sequence wrap and stale
input expiry, and verify that an empty room consumes no timer. Exercise browser
input and rendering with a real guest, paired tabs and a local Worker with
two separate clients. Keep Internet relay checks distinct from in-process
transport tests. A successful local Worker run does not establish production
availability or concurrency capacity.
