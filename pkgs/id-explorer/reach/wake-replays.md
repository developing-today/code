# Wake Rush replays and automatic Cloudflare sync

Finish a bay without retrying. Completed standard runs are cached locally and
uploaded automatically to Cloudflare on the hosted edition. Choose **Replay & export**
on a result, or **Scores → Cached runs → Replay** on a cached split or full run.
The viewer checks the whole voyage from bay one before showing playback.
A split's points and time cover the last bay. The viewer shows the running
total. Use **Pause**, **Step** and the speed selector to examine a rescue.
**Export JSON** saves the controls locally. To open a file offline, choose
**Records & paint → Open replay file** in the same edition of Wake Rush.

## What the check means

The host retains the loaded Aurora Reach guest and instantiates a separate
copy for replay with no imports. It executes 60 Hz physics and ordered guest
commands through `stepSurf` with no live game callbacks. It checks the
installed guest SHA-256, rules version, legal transitions, exact terminal
frame in every bay and final WR1 snapshot. For a cached score row it also
checks score, frame count, difficulty, lap, stage and completion. The checked
score comes from the simulated guest. The file cannot select a guest, URL,
initial checkpoint, clock, player or destination.

`wake-rush/60hz-wr1/v1` is a Wake-specific control log. Its JSON fields
are rules, build, level, seed, bays and end. Each bay has controls and next.
A control is the existing U+3000-offset 13-bit save sample, optionally
preceded by a decimal repetition count of at least two. Next is the upgrade,
`again` after a winning lap, or null at the end. A file may cover up to
12 bays of 3,240 frames each and must fit in 128 KiB. Longer voyages remain
playable. The local cache retains up to 64 results or 512,000 JSON code
units and prioritizes the highest completed score at each difficulty.
Practice, missing earlier bays, missing build hashes and evicted history
may have no replay. A lost attempt may be replayed but stays incomplete.

## Automatic Cloudflare upload and standings

On the hosted edition (`data-league="1"`), finishing a completed standard run
caches it locally and emits `id-sync-state` while uploading automatically to
Cloudflare. When a signed-in player does not yet have a League profile, their
real Launchpad profile name and portrait are bound automatically without a
manual form or legacy animal avatar. When a replay recording is available, it
is uploaded to the **Replay checked** tier; if replay verification is
unavailable or rejected for compatibility, the run falls back automatically to
the **Self-reported** tier. If the player is offline or a request fails, the
run stays in a retry queue in `localStorage` and syncs automatically when back
online or when opening **Scores**. Signed-out players keep their runs cached
locally until they sign in.

The **Scores** dialog defaults to **Replay checked** on the hosted edition and
displays the player's global rank from Cloudflare across all difficulties, bays
and laps (`cohort=all&trust=all`, combining verified and self-reported runs as
`viewerRank` of `totalPlayers`). **Replay checked** and **Self-reported** remain separate
standings. Choose **Verify & replay** to check the signed receipt against the
hosted issuer, match it to the row and replay the pinned release in a separate
worker. The viewer reports an unavailable edition when the signed score checks
out but the installed viewer cannot play those rules.

Export omits run IDs, profile, credentials and unrelated saves. An unsigned
JSON file requires the original guest and matching JS rules. A signature check
depends on the current origin's key registry and release archive. Missing
artifacts fail verification. The format remains separate from `id.run/v1`.
Players can withdraw their League profile and all scores at any time from the
**Scores** dialog. See #28052, #28055 and #28105.

## Implementation surface (`src/wake-verified.mjs`, `src/wake-league.mjs`, `src/replay-library.mjs`)

- `src/wake-verified.mjs` exports `replayBodyLimit` (`maxReplayBytes + 1024`), `initializeVerifiedWake(query)`, `submitVerifiedWake(storage, query, viewer, board, message, env, origin, moderation, check)`, and `verifiedWake(query, viewer, board, env, origin, blocked, check)`.
- `src/wake-league.mjs` exports `controls` (`["touch", "pointer", "keyboard", "gamepad", "mixed", "unknown"]`), `orders` (`best`, `fast`, `recent`), `better`, `wakeBoard(params, check)`, `initializeWake(query)`, `submitWake(query, viewer, board, message, check)`, and `wakeStandings(query, viewer, board, isHidden = null)`.
- `src/replay-library.mjs` exports `inspectReplay(bytes, { inspect, pins }, expected)` and `mountReplayLibrary(...)`.

## Verification

From `pkgs/id-explorer`, run the following on Fleet with Node 24.
The pilot and browser checks additionally need a staged Aurora Reach build
and the browser environment described in the package README.

```sh
node --test test/wake-replay.test.mjs test/wake-records.test.mjs
node test/surf-pilot.mjs
node reach-portable.mjs
node test/surf-browser.mjs
node test/wake-sharing-browser.mjs
```
