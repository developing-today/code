# Super gestures and stickers

PR #27751 supplies the motion catalog, sticker art, achievement renderer and theme presets. The hotel still draws each player’s existing profile face, coat and sewn patch. Shared clock phases drive matching dance tempos. Local sighting times drive one-shot waving and hat tips. The movement engine owns actual chairs, falls and jumps. The tube owns its passenger transformation. No new socket fields are required.

Use the hotel menu to wave, dance, rave, cheer, tip a hat, shrug, sleep or send a sticker. Walking wakes a sleeping avatar. Dance and rave end on a jump or movement. The room records the same bounded action IDs as before. The private route log only accepts menu values and the court trophy. Speech stays in the public chat flow. The latest message is announced in a polite live region. Up to three recent lines per visitor share collision-aware placement. The newest message gets priority. The transcript retains the existing limit of 40 entries and players can still mute chat.

Only the server's existing trophy pose selects Court top ten. A decorative trophy is absent from the sticker catalog presented to players. The client does not issue proofs or grant new achievements. Additional verified badges need their own server-side award predicates. There are no directed gifts, level changes or gameplay privileges in this change.

The build stages expressions.mjs and avatars/actions.mjs, bundles marks.mjs with esbuild and adds all three files to the shell cache. Rich stickers and palette overrides load after the first hotel frame. Text labels remain available if the deferred bundle fails. House, Winter glass and Lantern parade follow their corresponding preset name and speech colors. Timing uses Date.now for the common beat. Clock skew can affect dance synchrony, and a repeated action with the same ID between network samples may continue its current visual phase.

## Verification

From pkgs/id-explorer run node --test super/expressions.test.mjs super/art.test.mjs super/labels.test.mjs super/history.test.mjs test/super-cache.test.mjs. Run node super/online-smoke.mjs for two Chromium visitors, peer chat, wave, rave and goal sticker, then inspect the greeting and sticker screenshots. Use the release smoke test after staging to confirm a real offline shell reload with all three modules. A passing simulation alone does not verify a live deployment.

## Implementation contract (`expressions.mjs`)

- **Exports & catalogs**: `expressions.mjs` exports 7 symbols:
  - `gestures`: `['wave', 'dance', 'dance_rave', 'cheer', 'tip_hat', 'shrug', 'sleep']` (7 gestures).
  - `stickers`: `['♥', '★', '☕', '♫', '⚽', '🥂', '✦']` (7 stickers, omitting any decorative trophy glyph).
  - `choices`: `[id, label]` pairs combining `gestures` (raw `'wave'`/`'dance'`, `ACTION_CATALOG[id].label` for the rest) and `stickers`.
  - `duration(id)`: returns `ACTION_CATALOG[id].durationMs ?? 0` for gestures, `5500` ms for `'trophy'`, and `4000` ms for stickers or other IDs.
  - `interrupt(id, moving, jumping)`: checks `ACTION_CATALOG[id].interruptOnMove` and `interruptOnJump` (`false` for non-gestures).
  - `poseClock()`: validates with `isValidAction(action)`, tracks per-actor `{ actionId, startedAtMs }` with a 256-actor eviction cap (`active.size >= 256`), and delegates to `computeActionFrame(state, now, { reducedMotion: still })`.
  - `speech()`: returns `{ push, lines, delete }`, retaining up to 3 newest-first lines per speaker (`{ text, until: now + 6200 }`, 6,200 ms TTL) with a 128-speaker eviction cap (`active.size >= 128`).
- **Test coverage**: `super/expressions.test.mjs` runs 6 named tests (`Action clock`, `Gesture log`, `Chat`, `Portrait`, `Stickers`, and `Verified badge oracle (S5.12)` confirming catalog-validated server badges ignore forged cosmetic fields and reject unknown or Pool IDs).
- **Companion staged/bundled modules**:
  - `avatars/actions.mjs` exports `ACTION_CATALOG`, `isValidAction(actionId)`, `computeActionFrame(actionInput, nowMs = 0, opts = {})`, `triggerAction(state, actionId, nowMs = 0, opts = {})`, `stepAction(state, nowMs = 0, signals = {})`, and `createActionController(opts = {})`.
  - `marks.mjs` exports `chrome(skin)`, `isValidBadge(badge)`, and `drawMark(c, p, box, now, reducedMotion)`, and re-exports theme preset/registry helpers (`themes/presets.mjs`, `themes/theme-registry.mjs`), role helpers (`themes/roles.mjs`), and achievement helpers (`ACHIEVEMENT_CATALOG`, `listVisibleAchievements`, `verifyAchievementClaim`, `drawAchievementBadge` from `avatars/achievements.mjs`).
