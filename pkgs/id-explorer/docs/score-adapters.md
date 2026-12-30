# Using the ID replay services

[Contract and acceptance criteria](portable-verification.md) · [Delivery ledger](https://github.com/developing-today/code/issues/28052)

### Separate the game from the host

A game owns its seed, pure transitions, state and terminal outcome. The wrapper owns sign-in, HTTP, selected public controls, chat and peer discovery. The replay consumer never gets a live service dispatcher. See `../player/club/app-services.mjs` for the shared score adapter and `../src/score-verifier.mjs` for the server boundary.

```js
import { createScoreAdapter } from "./club/app-services.mjs";

const points = createScoreAdapter(
  (app, record, settings) => {
    if (app !== "rescue" || record.phase !== "finished") return null;
    if (record.rescued > settings.crew) return null;
    return 100 * record.rescued;
  },
  { max: 900 },
);

// The host constructs the guest using its pinned release. Never deserialize
// a "verified" object supplied by a player and pass it to this function.
const replay = await verifyRunTranscript(bundle, {
  createGuest,
  expectedBuildSha256,
  requireEffects: true,
  maxSteps: 4096,
  yieldAsync: false,
});
const result = points(bundle.header, replay);
```

Bound a host verifier by `maxSteps` only. Do not pass `maxCpuMs`: workerd freezes `performance.now()` during synchronous work, so the budget never trips there, and under Node it trips only when the machine is busy, which would make the same run verify on one try and not the next.

Zero is a valid score. Null means no eligible score. A host must also check legal inputs and settings, allowed version, canonical terminal state and disclosure policy. Import the same rule in both the comparison worker and the publisher.

### Bricks scoring

Both releases report `0.1.0`. The verifier selects the scoring contract from the initial record of the exact host-pinned guest, checks the terminal record against the same contract and signs `scoringPolicy` alongside the build and validator digests.

- `bricks-classic-v1` awards ten points per brick on one wall. A win clears all 40 bricks. A loss exhausts the lives.
- `bricks-combo-v2` adds five points per consecutive hit up to a 50-point hit, then pays 50 times the level on a clear. The first championship pays another 100 per surviving life. Only a natural loss or that championship in normal mode qualifies. The recorded controls exclude hints even after repayment, forfeits and restarts.

Verified standings default to the installed Bricks build. Use an explicit build digest or source revision to inspect a previous release. The two rulesets, pre-policy receipts and distinct settings have separate ranks. Unversioned self-reports retain the classic limit.

Set `ID_BRICKS_WASM` to the current release and `ID_EARLIER_BRICKS_WASM` to the classic release for the paired replay oracle. To exercise a classic-only stage in either the release or Chromium test, set `ID_BRICKS_CLASSIC=1` and point the current artifact paths at that stage. The same seed and 89 ticks yield 50 classic points and 65 combo points.

### Register a public game

1. Stage the guest with `bash build-starter.sh` and check its digest against the staged `built/try/player/catalog.json`. Register the static module in `src/realms-release.ts`. Never dynamically execute submitted JavaScript or use graph uploads as official validators.
2. Define legal actions, fixed participant projection, settings and events in `player/club/score-proof.mjs`. Reject extra fields recursively. Keep real identities, private drafts and raw service logs out of the public projection.
3. Add the terminal rule to `player/club/app-services.mjs` with upper bounds, roles and completion invariants (`solo` for `roc-web-wasm` guests verified by `src/score-verifier.mjs`; Super native JS-reducer games such as `lanterns` and `rally` register separately in `superBoards` and verify via `JS_REDUCERS` in `src/runs.mjs`). Test an incomplete, restarted, assisted and terminal guest, a valid zero and a forged score.
4. Mount the shared scorebook with local storage and optional host transport. The live mode uses rotating challenges for contiguous batches. Missing a witness interval disqualifies live status. An offline run can still receive a signed simulation result. Server timing proves continuous participation by a session, never human play.
5. Verify with `test/score-adapter.test.mjs`, `test/score-verifier.test.mjs` and the replay browser tests. Set `ID_BRICKS_WASM` to the released guest path for the reference integration test. Replay a run after replacing the installed binary.

### External inputs and privacy

Use `RunSession.issueEffects(allow)` in the live wrapper. Resolve, reject or cancel each approved handle once at delivery. Replay matches pending requests before delivering recorded events in tick order and can advance without wall-clock waits. Effects that bypass these hooks are outside the guarantee. Current public solo rules exclude effect-bearing sessions. Authenticate outcome-changing inputs before admitting such a game to competitive standings.

Private archive permission does not authorize a public post. Confirm the reviewed projection or opt in to live sharing. Permanent replication is a separate decision. Peers may retain copies after a provider removes its listing. Use a dedicated public store, never a workspace or private save directory.

### Resolve an old score

- Retrieve `/.well-known/id-run-keys.json` on the chosen HTTPS host. Pin its expected public key independently. A key ID is SHA-256 of the raw Ed25519 public key. A valid signature alone does not establish official status.
- Verify the receipt and compare the run ID, evidence digest, build, settings, seed, final state and points. The app digest identifies the guest. The revision names the host release. Retrieve `/try/validators/v1/release/<revision>.json` and `/try/validators/v1/sha256/<digest>.wasm`. The first-party replay worker route checks the release's worker digest and forbids outbound connections.
- Open `/try/player/replays/?id=<object-id>` to inspect a copied envelope. A receipt can link to its run even if the original page disappears. Treat alternative validators as comparisons and keep untrusted objects quarantined.
- Query `/try/league/api?scope=bricks&cohort=all&trust=verified_tier`. Use `trust=audited` for live and `trust=verified` for replay. Optional filters include `build`, `revision`, `since` and `until` (inclusive signed receipt timestamps in Unix milliseconds). Select settings with `cohort`.

### Verify a first submission against an older build

The v1 run header names an app, app version and guest SHA-256. It has no
release revision. An operator may approve one immutable release for that
tuple. The [score verifier](../src/score-verifier.mjs) rejects ambiguity,
including a collision with the current registration. A current validator
must still be registered for the game. An absent historical registry
preserves the existing current-build behavior.

Use [prepareScoreHistory](../score-validator-history.mjs) in a trusted
first-party build. Give it up to 32 approved pins and a synchronous
reader of the operator's private archive. Each pin contains the app ID
(`appId`), `appVersion`, full Git `revision`, `buildSha256` and the
independently recorded `releaseSha256` of the exact descriptor bytes.
The helper uses the paths written by [archive-validators](../archive-validators.mjs).

The helper checks each descriptor and import-free guest before producing
static module imports. This profile requires the same guest and validator
digest and exact runtime, replay engine and scoring service matches with
the executing host. The resulting receipt covers those pins and the
current input grammar and verifier digests. Rebuild the registry together
with the host. Never accept a module, revision or registry from a player.

The host can stage the returned `source` beside the files in `modules`
and bind its default export as `RUN_VALIDATOR_HISTORY` on the verifier.
Each Wasm import must be a trusted precompiled module. The host also
supplies a synchronous `allowHistoricalScore(evidence)` decision and
the first-party `PACKAGES` binding. Only explicit approval permits replay.
The verifier checks the archived descriptor bytes against the pinned hash
and checks approval again across asynchronous boundaries. It never runs
code downloaded at request time. This helper activates no live binding.

Historical effects cannot produce a legacy receipt. Only a trusted private
competition may request a graph-only simulation. It must separately check
the recorded dependencies, eligibility and publication policy before it
can issue its own receipt. Existing signed receipts, board policy,
consent and witness rules stay separate. Approval to run a historical
validator grants no authority to combine its scores with another version.

For the Fleet integration proof, set `ID_BRICKS_WASM` to the earlier
first-party module, `ID_BRICKS_REVISION` to its Git revision and
`ID_NEXT_BRICKS_WASM` to a different first-party build. Run
`node --test test/score-verifier.test.mjs` in this directory. A private
test archive and separate fresh score stores exercise first submission
before and after replacement. The workerd case separately links the
generated registry through static imports and tests missing or changed
descriptor bytes in a local R2 fixture.
