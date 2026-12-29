# Give a pure game optional online features

Keep the simulation deterministic. Emit records from the guest. Let the host decide which services are available and render their controls outside the game. A headless client can consume the same records with no network or account.

## Add a solo points board

1. Use the Roc app kit's `RunEnvelope.solo_run`, `solo_points` and `encode_run_records` as in Trio Drop. Include the phase and total score. Only a final loss or completion qualifies. A cleared wave can lead to another wave.
2. Register the game ID, terminal phase, outcome, player and optional maximum in the `solo` registry in `app-services.mjs`. The player and League Worker share the rule. A new metric, mode or difficulty needs its own board policy. Keep such scores out of the default points cohort.
3. Add a real terminal record and a nonterminal record to `test/app-services.test.mjs`. Check the board, privacy and malformed requests in `test/league.test.mjs` (and `test/super-leaderboards.test.mjs` for Super boards). Run `node test/pacifism-league-browser.mjs` against staged player assets with Chromium and playwright-core.

## Compose a host

```js
const services = createAppServices({
  id,
  hosted: publicHost && !offlineEdition,
  params: new URL(location.href).searchParams,
  request: fetch.bind(globalThis),
  canonicalRunJson, // from live-session.mjs
  active: () => !locked && !replaying && !inSharedMatch,
});
const scores = mountScorebook({
  id,
  game,
  host: details,
  redraw,
  storage: () => ownerStorage,
  services,
  eligible: () => eligibleRun(session, restored),
  restartForWitness: async () => startFreshRecordedSession(),
  exportRun: () => session?.exportBundle(),
  listStoredRuns: async () => runStore?.listRuns({ appId: id }) ?? [],
});
// After each update or render, while this solo game is active
scores.sync(guest.records());
```

The scorebook only records a finished transition. Restored, stepped, offline, truncated or modified runs use a separate private practice best. Unsupported or contradictory results are excluded. The current `solo` rules apply to Asteroids, Space Invaders, Trio Drop, Bricks and Yacht. Pacifism uses its own eight cohorts and Midway keeps its per-seat rules.

Super native JS-reducer games register separately in `superBoards` (`lanterns`: max `5575`, step `5`; `rally`: max `9999`, step `1`; `metric: "points"`, `order: "desc"`, with `pool` explicitly excluded), exposed via `hasSuperBoard`, `superBoardRule`, `maxPoints` and step-checked `validPoints`. Keeping `superBoards` separate from `solo` ensures `scoreGame()` in `src/score-verifier.mjs` (`id === "pacifism" || hasSoloBoard(id)`) routes only WASM guests through the `roc-web-wasm` verifier while `src/runs.mjs` routes JS-reducer replays (such as `rally`) through `JS_REDUCERS` / `super/sdk.mjs`.

A custom surface can call `services.discussions()` to render per-game chat and forum links. Call `services.standings(2)` to read the default board or pass `true` as the second argument for followed players. The built-in view refreshes every 30 seconds while open and visible. A write requires a separate user gesture and a signed-in account. Never pass a save or a guest-supplied action to the transport. Only a dedicated composer sends a message.

## Verified results

Public standings opens the verified tier for the five solo games and Pacifism. The player checks each receipt against the current site's Ed25519 keys at `/.well-known/id-run-keys.json`, validates its content ID and binds the game, score, player and replay. This trusts the HTTPS site for keys. It does not independently pin the issuer key. Release, validator, mode and settings groups rank separately. The replay link uses the signed run ID on this site.

Choose **Review current run** or **Saved runs** while signed in. The preview contains the exact public header and frames. It excludes local player identities, unrelated data and the guest's requested score. The public server associates the signed-in player ID with the submission. Publication uses a fresh stable run ID and the host recomputes the result. Retries of the same publication reuse that ID. Replication requires a separate choice and can leave permanent copies.

A complete offline recording can be submitted later for replay checking. A restored save, unsupported input, missing evidence or assisted run cannot be submitted this way. Playback checks do not prove live observation or human input. The legacy board remains available through **Legacy scores**. Its numeric scores are self-reported, even when the Worker checks their bounds.

Run `node --test test/score-proof.test.mjs` and `node test/score-phone.mjs` with Playwright Chromium installed to check the disclosure boundary, signed standings and the phone flow against local fixtures.

## Live sharing

Choose **Share a live run** and **Start over & share live** to start a fresh single-player session. Publishing begins immediately and stops with that session. Host callbacks must return a fresh RunSession with exactly one start frame. A second independent recording uses a fresh public ID and excludes the guest result, custom files, profile and unrelated events. The server rotates a challenge on every contiguous batch. Missing challenges downgrade to replay, and an interrupted upload leaves the original local recording available for separate review. Stopping sharing cannot recall a previous batch. Only an authenticated live receipt is labeled as witnessed.

## Private history

The five solo adapters keep ten recent finishes and five top standard finishes per local player and game. A result may belong to both lists. Practice appears only in recent attempts. An existing all-time best stays intact when an older scorebook is loaded. History begins with the next finish, since an old best has no trustworthy timestamp. Local history uses the scorebook's existing storage scope and private backup policy. No history is sent to League.
