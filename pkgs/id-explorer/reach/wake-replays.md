# Wake Rush local replays

Finish a bay without retrying. Choose **Replay & export** on its result,
or **Scores → My scores → Replay** on a recorded split or full run.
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
frame in every bay and final WR1 snapshot. For a local score row it also
checks score, frame count, difficulty, lap, stage and completion. The checked
score comes from the simulated guest. The file cannot select a guest, URL,
initial checkpoint, clock, player or publishing destination.

`wake-rush/60hz-wr1/v1` is a Wake-specific control log. Its JSON fields
are rules, build, level, seed, bays and end. Each bay has controls and next.
A control is the existing U+3000-offset 13-bit save sample, optionally
preceded by a decimal repetition count of at least two. Next is the upgrade,
`again` after a winning lap, or null at the end. A file may cover up to
12 bays of 3,240 frames each and must fit in 128 KiB. Longer voyages remain
playable. The local archive retains up to 64 results or 512,000 JSON code
units and prioritizes the highest completed score at each difficulty.
Practice, missing earlier bays, missing build hashes and evicted history
may have no replay. A lost attempt may be replayed but stays incomplete.

## Optional hosted sharing

**My scores** stays local. On the hosted edition, **Review & share replay**
first checks the local score against its controls. Inspect the exact file
under **Preview replay JSON**, watch it, or return without sending it. The
consent checkbox starts empty on every review. **Publish replay** submits
the reviewed file, control category and consent. This publishes the complete
route through the selected bay, including all earlier bays. Anyone can keep
a copy. **Share score only** continues to publish a self-report with no
replay. The portable edition has neither publishing option.

**Replay checked** and **Self-reported** use separate standings. Choose
**Verify & replay** to check the signed receipt against the hosted issuer,
match it to the row and replay the pinned release in a separate worker.
The viewer reports an unavailable edition when the signed score checks out
but the installed viewer cannot play those rules.

The archive uses the current player's local storage namespace outside the
backup allowlist. No recording goes to League automatically. Export omits run IDs,
profile, credentials and unrelated saves. A file is editable and proves
neither live play nor identity, original controls, or absence of retries.
Local consistency never upgrades a public self-report. An unsigned JSON
file requires the original guest and matching JS rules. A signature check
depends on the current origin's key registry and release archive. Missing
artifacts fail verification. The format remains separate from `id.run/v1`.
See #28052, #28055 and #28105.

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
