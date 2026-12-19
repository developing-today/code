# Give a pure game optional online features

Keep the simulation deterministic. Emit records from the guest. Let the host decide which services are available and render their controls outside the game. A headless client can consume the same records with no network or account.

## Add a solo points board

1. Use the Roc app kit's `RunEnvelope.solo_run`, `solo_points` and `encode_run_records` as in Trio Drop. Include the phase and total score. Only a final loss or completion qualifies. A cleared wave can lead to another wave.
2. Register the game ID, terminal phase, outcome, player and optional maximum in the `solo` registry in `app-services.mjs`. The player and League Worker share the rule. A new metric, mode or difficulty needs its own board policy. Keep such scores out of the default points cohort.
3. Add a real terminal record and a nonterminal record to `test/app-services.test.mjs`. Check the board, privacy and malformed requests in `test/league.test.mjs`. Run `node test/pacifism-league-browser.mjs` against staged player assets with Chromium and playwright-core.

## Compose a host

```js
const services = createAppServices({
  id,
  hosted: publicHost && !offlineEdition,
  params: new URL(location.href).searchParams,
  request: fetch.bind(globalThis),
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
});
// After each update or render, while this solo game is active
scores.sync(guest.records());
```

The scorebook only records a finished transition. Restored, stepped, offline, truncated or modified runs use a separate private practice best. Unsupported or contradictory results are excluded. The current rules apply to Asteroids, Space Invaders, Trio Drop, Bricks and Yacht. Pacifism uses its own eight cohorts and Midway keeps its per-seat rules.

A custom surface can call `services.discussions()` to render per-game chat and forum links. Call `services.standings(2)` to read the default board or pass `true` as the second argument for followed players. The built-in view refreshes every 30 seconds while open and visible. A write requires a separate user gesture and a signed-in account. Never pass a save or a guest-supplied action to the transport. Only a dedicated composer sends a message.

These boards are **self-reported**. The Worker validates identity, board, fields and bounds. A client can invent a score within bounds. Replay verification requires a separate trust policy.

## Private history

The five solo adapters keep ten recent finishes and five top standard finishes per local player and game. A result may belong to both lists. Practice appears only in recent attempts. An existing all-time best stays intact when an older scorebook is loaded. History begins with the next finish, since an old best has no trustworthy timestamp. Local history uses the scorebook's existing storage scope and private backup policy. No history is sent to League.
