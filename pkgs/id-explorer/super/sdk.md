# Super games · replay acceptance ledger

Issue #27664. A deterministic cabinet should have one source of truth for live play, watch and replay. The developer supplies an initial state and pure reducer. The SDK captures only the data sent explicitly through that interface.

| Requirement | Acceptance oracle                                                                                                                                                                                        |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Provenance  | A game ID, immutable build, settings schema, normalized settings, seed and run ID accompany every export. Refuse imports for a different build.                                                          |
| Controls    | Pause prevents continuous ticks. A next tick advances exactly once and keeps the game paused. Record input changes, setting revisions, starts, restarts and termination with monotonic sequence numbers. |
| State       | Keep a full isolated JSON frame per event. External mutation cannot change history. Never omit a step silently.                                                                                          |
| Replay      | Recompute all frames with the registered build. Detect a changed score, event order, frame or lifecycle. Replay seeking changes only the viewer.                                                         |
| Watch       | Subscriber gets the current snapshot and later frames in sequence. Detaching prevents further updates.                                                                                                   |
| Rankings    | Compute scores from replayed state, separate manual or offline play, and require an external authority for official rankings. Pool has no score.                                                         |
| Durability  | Support a host-owned sink and explicit export. Account-scoped private backups, consent and server validation must be verified separately.                                                                |

Fleet execution and integration evidence remain pending.

## Add an app

Use a stable build string, JSON state and pure functions. Define the legal controls before connecting any public input. For a continuous game the host calls `tick()` from its fixed-step simulation. Rendering and watching never advance the simulation.

```js
import { createRun, verifyRun, replay } from "./sdk.mjs";
import { rallyGame } from "./rally.mjs";

const run = createRun(rallyGame, {
  seed: 17,
  settings: { hz: 60, duration: 1440, mode: "practice" },
  online: () => api.online(),
});
const stop = run.watch((frame) => paint(frame.state));
run.input({ direction: 1 });
run.tick();
run.pause();
run.nextTick();
run.resume();
run.end();
stop();
const record = run.export();
const result = verifyRun(rallyGame, record);
if (result.ok) {
  const viewer = replay(rallyGame, record);
  viewer.watch((frame) => paint(frame.state));
  viewer.play();
  api.onClose(() => viewer.close());
}
```

Implement `id`, `build`, positive settings schema `version`, `init(seed, settings)` and `step(state, input, settings)`. Optional `validInput`, `validSettings`, `configure(state, settings)`, `finished(state)`, `score(state)` and `ranked` tighten the contract. A verification failure identifies the first inconsistent sequence. An internally consistent transcript can still be forged. Only trusted code may use `assessScore` with an authority that checks admission, allowed settings, elapsed time, identity and replay protection. No authority is configured here. Do not rank pool or other unscored fixtures.

`input` and `settings` replace the entire corresponding object. Include only explicit game controls, never browser events or unsent chat. A restart increments the round and resets tick and input. Settings revisions continue through restarts. An ended run is terminal. Create a fresh instance for the next attempt. Every frame includes elapsed milliseconds, origin, tick, round, settings and revision, mode, active input, action payload and full logical state. Clones isolate consumers. A watcher that throws is detached and reported via `onError`. A new watcher receives the current frame immediately. The replay player also supports `pause()`, `next()`, and zero-based `seek(index)`. Local callbacks are synchronous. Network spectators need their own authenticated and bounded transport.

## Private backups

Rally uses this SDK for live simulation and replay. Its private backup switch is off by default. Do not upload a run unless the current owner explicitly enabled that feature. `await replayArchive()` returns null for a guest. Each signed-in archive binds every request to its initial account. Invoke `save(game, record)` on completed records, `latest(game)` to verify and restore the newest one, and `removeLatest(game)` to delete only the most recent record and its named children. Every write needs an owner-scoped receipt. A small recording is one native graph file. Larger recordings publish an index only after writing all graph segments. Failures remain visible to the host. Local route journals and these recordings use separate namespaces.

## Verification and scaling

Tests in `sdk.test.mjs` exercise state and lifecycle isolation, corrupted records, rankings, watched replay, 480 simulated Rally ticks, signed-in archive paging through a stand-in transport, and failed uploads. Run those alongside `segments.test.mjs` and verify the native graph codec and real private Worker separately. Fleet and production outcomes remain pending.

- The in-memory recorder fails explicitly at 32,768 frames, 1 MiB per frame, or 16 MiB of encoded frame and header content. At 60 Hz, ticks alone reach the first cap in about nine minutes. Move encoded pages into an IndexedDB worker with checkpoints, backpressure, and a resume cursor before increasing duration tenfold. Compare compact deltas with independently verifiable full checkpoints. Validate cold and warm p95 record and seek costs against 10 ms and 1 ms targets. Never count a projection as evidence of a measured budget.
- The private reader allows 512 KiB per page, 96 segment requests and 32 listing pages. Verify interruption recovery with real private storage before considering server-side collection. Raise effectiveness through batching, compression and verified range reads, then partition by owner and immutable run ID. The initial API restores the latest recording only. Keep arbitrary browsing, automatic retry, quota reporting and production restoration open under #27664.
- Replay imports require the same deterministic game build. No authoritative ranked service or arbitrary third-party game instrumentation is implied. Verify cross-engine floating point behavior, replay nonces, offline labeling, moderated spectators and server-side rules before issuing awards.

## Interrupted backup recovery

Use the same signed-in account when retrying. A completed backup keeps its original r1 graph manifest and c1 child format. The service lists keys strictly after the cursor, returns tombstones, and checks each owner, key and base revision. Reusing a deleted name requires the tombstone revision. No replay request exceeds 512 KiB.

Large saves calculate the segment digests in one streaming pass and upload in a second pass. Before any child upload, a fixed-width graph receipt reserves the final manifest name with a random nonce and the expected digests. Publishing and aborting both compare against the exact staging revision. Only one can win. Current readers skip incomplete entries. Older readers may report an unknown format during an upload and can read the completed result. An uncertain publish is reconciled against the exact child receipts. A failed upload checks each child digest before deleting its revision, fences a timed-out empty slot and removes the receipt last.

Every subsequent save calls `await archive.recover(game)`. Hosts can also call that explicitly. Each pass handles up to four aborted or expired uploads, skips active stages and scans at most 32 list pages. A writer limits segment submission to 25 minutes on a monotonic clock. Recovery requests the service time on each private list page. It reclaims a staging reservation only when the service clock is more than 30 minutes past the service timestamp. If either timestamp is invalid or an older service omits its clock, the reservation stays in place. Explicit aborts can still be retried. Save checks the reservation before each new child and publication requires its exact revision. Interrupted rollback leaves the abort receipt for a later pass. Recovery needs an authorized request and available storage. There is no server-side scheduled sweep. Old orphan pages without receipts are eligible for reuse only on an exact same-record retry. Never delete unrelated pages by prefix.

Delete latest first writes an account-scoped, reusable d1 intent with the chosen recording name and revision. It removes only the confirmed child revisions, removes the manifest last and clears the intent. Repeating the command after reload resumes that target even if a newer recording arrived. A changed revision or an unavailable service interrupts cleanup. If only the final intent removal failed, the content is gone and the next call may clear that pin without deleting any further content. Tombstones retain their name quota. If the store cannot reserve a deletion intent, nothing is removed. Reserve a slot at account creation or add atomic batch deletion on the service to cover completely full accounts.

The fault-injection cases exercise short list pages, interrupted upload and rollback, process loss, tombstone reuse, late delivery, quota, revision changes and retries against older and newer neighbors. They use the real SDK and segmented codec with a substitute graph envelope and transport. Confirm live storage behavior separately.

## Implementation contract (`sdk.mjs`)

- **Exports**: `sdk.mjs` exports 6 functions: `createRun(game, options = {})`, `verifyRun(game, record)`, `assessScore(game, record, authorize)`, `replay(game, record, options)`, `replayArchive()`, and `archiveStore(owner, graph, transport)`.
- **JSON & recorder bounds**: `json(value)` enforces `depth < 32`, total node `budget = 500000`, `string.length <= 262144`, and `key` length `1..128`, alongside the recorder caps `maxFrames = 32768` and `limit = 16 * 1024 * 1024` bytes.
- **Pool exclusion hardening**: `isExcludedPool(v)` rejects ill-formed UTF-16, strips combining/control/format/zero-width/BiDi characters, iteratively percent-decodes up to `MAX_PERCENT_DECODE_ROUNDS = 16` (treating residual `%` as excluded), normalizes via `NFD` then `NFKC`, and blocks 8 Pool IDs (`pool`, `super-backroom-pool`, `backroom-pool`, `super-pool`, `pool-table`, `backroom-pool-table`, `super-pool-table`, `super-backroom-pool-table`) plus their hyphenless equivalents. `verifyRun` keeps Pool replays valid while disabling scoring, and `assessScore` never invokes `authorize` for excluded Pool IDs.
- **Test coverage**: From `pkgs/id-explorer`, `node --test super/sdk.test.mjs` runs 15 named tests covering lifecycle/replay/scoring/viewer/Rally oracles, private archive upload/failure/cleanup/deletion fault injection, `Pool exclusion oracle`, `#27784 recovery clock oracle`, and `#27784 recovery bound oracle` (32 distinct pages and repeated-cursor refusal).
- **Reference cabinet (`rally.mjs`)**: Exports `rallyGame`, `replayRally(seed, sequence, until)`, `decode(text)`, `drawRallyReplay(canvas, events)`, `claim(room, id, now)`, `release(room, id, now, score)`, `passTurn(api, lease, score, now = Date.now, delay = setTimeout)`, `courtExplanation({ team, signed, shared, paused, offline })`, and `rally(api, watch = false, deal)`, and re-exports `{ advance, serve, over, half, hoop, snapshot, idle }`.
