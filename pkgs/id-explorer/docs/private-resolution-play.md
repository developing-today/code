# Confirming a changed dependency in a private player

The private host can connect [signed resolution](namespace-overrides.md)
to an import-free game, its local recording and a [private competition](score-boards.md).
No public player, route, release or service binding enables this automatically.

This adapter handles one startup `graph.get` of a named UTF-8 scalar.
The query uses a namespace ID or a permanent primary account spelling
and path. Only fresh play looks up the existing primary claim. The signed
binding identifies raw bytes. The answer uses `via: "kept"` because the host must
already hold the exact object. The ledger records the actual selection
rule and reason. Other reads and privileged code admission remain outside
this adapter.

## Host wiring

Create one `resolutionPlayer` from `src/resolution-player.mjs` for the
authenticated owner, device, app and approved release. Supply the account
`authority`, a prepared `trust` as described in the resolver contract,
the local `TakedownPolicy`, and a synchronous `records()` returning all
signed preferences. Pin the compiled `module` and competition `profile`
together at installation. The host must independently authorize execution
and enforce the release's resource budget. Never install a module supplied
by a run, a replay or an uploaded preference.

- `allowed()` checks the active identity, device and approved release.
  `consent()` reads the current private archive and score permissions.
  Permanent replication is outside this flow.
- `trust.eligible` checks the binding, name, namespace, visibility and
  dependency closure for fresh play. `trust.historical` and `trust.local`
  use the offline issuer pin and the owner's authorized local inventory.
  The takedown projection checks object, binding, name and namespace
  resolution. In this host the name ID is the graph digest of the exact
  UTF-8 path from `splitName`, scoped by the stable namespace ID. No
  guest field supplies a binding ID, name ID or classification.
  An annotation records only its scope, state, fixed label and rationale
  class in the signed trace. It never changes the chosen target.
  A suspended binding can be skipped for a ranked fallback. An explicit
  unavailable pin cannot silently move to another binding.
- Every live control checks the signed selection again. Replay and private
  scoring use only the original signed namespace, path, binding and target
  to check the current local policy. They perform no new name lookup.
  A suspended selection remains marked on held replay and cannot earn
  rank while the suspension stands. Looking up the same bytes by hash or
  an independently eligible binding retains its original permissions.
- `held(target, binding)` returns the already verified local bytes and
  binding version. Missing, unsafe or mismatched data cannot run.
- The competition uses the host's synchronous `current` and optional
  `strengthen` policies. Register `player.competition` on the private
  score host with the observed input setup. Keep that binding across
  requests. Eligibility is rechecked at issuance and every standings read.

The host connects the trusted player surface as follows.

```js
const controls = player.controls({ drive, save, load, verify });
const surface = mountResolutionPlay(region, {
  ...controls,
  signal,
  allowed,
  history,
});
```

Import the mount function from `player/resolution-play.mjs`. Use a
top-level, host-owned region and a session abort signal. Revoke access and
abort on logout, application closure or an identity switch. Supply only
authorized history summaries with `runId` and `altered`. Never pass host
capabilities to the guest. For separate processes, keep these callbacks
inside the authenticated host boundary.

The resolver pauses for the signed confirmation request. Cancel and
Escape decline. After acceptance it rechecks the inputs and signs a new
ledger before the first answer enters the guest. `drive({view,input,tick})`
runs the host's normal input loop until completion. Treat view output as
untrusted app content. `save(owner, runId, bundle)` stores the private
transcript. `load(owner, runId)` retrieves the same header and frames.
The optional `verify(owner, runId, bundle)` submits stored evidence to
the private verifier and returns its result and receipt. Only a matching
owner, run and evidence commitment can display the verified points.

A retracted recording can replay under the offline safety policy with
held bytes. A missing or quarantined object leaves the ledger available for
inspection. The host never replaces a recorded dependency, fetches missing
bytes or refreshes a ranking for replay. Retraction rejects both a fresh
score request and a previously signed result. An override selecting the
default bytes remains practice-only on a published default board.

## Verification

Run `node --test test/namespace-play.test.mjs test/namespace-play-browser.mjs`
with Chromium available. The isolated browser drives an ABI fixture and the
private run and league handlers. On a combined checkout with the #32530
account modules installed, run `node --test test/namespace-play-intake.mjs`
to exercise a device-authenticated report, signed local suspension,
operator send, owner counter and restoration after the evidence window.

The host's synchronous `reconsider(target, decision, outcome)` hook sees
the restored projection inside the catalog transaction. It can consult
the existing local policy and return a graph proof ID or null. An invalid
result aborts the outcome, including the projection and notification.
An independent suspension still applies. Keep this hook local and free
of external effects. The private score host independently checks each
stored receipt on the next standings read. It can admit a restored result
without issuing another receipt or accepting a replacement recording.

## Compiled Trio Drop verification

The ordinary Core Graph and Trio Drop entry points do not issue startup
`graph.get` requests. The private entry point in `test/roc-resolution`
imports the repository's Trio Drop game and the regular Web ABI platform.
It asks for a fixture owner's `rules/block` binding. An exact `center`
answer keeps the normal opening. An approved `left` answer moves the
first piece one column. Other answers cannot start a game. The ordinary
entry point and published permissions remain unchanged.

With the pinned Roc toolchain, Zig, wasm-opt, wasm-tools and Chromium,
run `bash test/roc-resolution/verify.sh`. The script builds and validates
both entry points in a temporary directory. It compares the normal
opening against the unmodified game for every drop of the 84-point
seed-1 run and compares the changed view with a left move in the original.
The browser uses `drivePrivateTrio`, a manual input loop with trusted
controls, in an isolated host. The signed bindings, primary namespace,
ranking, composed policies, full replay and private standings are exercised
with the compiled game. A combined checkout with #32530 also checks a
signed operator suspension against these scores. All identities and
inventory are local test data.
