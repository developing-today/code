# #27664 · Local game replay in the Launchpad player

Keep recording off until a player asks for it. Accept only the host's trusted game catalog. Exclude utilities, the virtual machine, forms, peer sessions and private game state. Keep the game clock distinct from an explicit Step. Draw a second, passive board or a timeline without executing captured input. Do not write to the active guest, personal scores, public graph, or cloud storage.

Acceptance checks

- [ ] Start with no capture. Record in a solo game. Check start, manual step, held controls, automatic ticks, pause and resume, settings, checkpoint boundaries and restart.
- [ ] Rewind, advance one event, play and stop in a separate viewer. Confirm the host's live score and board stay put while reviewing. Close, then clear.
- [ ] Inspect the serialized projection. Verify raw commands, private words, uploaded artwork, profiles, peer actions and arbitrary game fields never appear. Validate scope isolation and corrupt data handling.
- [ ] Exercise capacity overflow and unavailable storage. A full or interrupted clip remains visibly incomplete. Never stop the active game for a recording failure.
- [ ] Verify staged imports in the normal and Midway offline builds. Test desktop and phone control visibility, focus return and lockout on account change.

## Scope of this slice

The **Game replay** disclosure follows the game's hints. Press Record at the point to remember. Review finishes the recording, suspends the normal local gameplay clock and opens a separate viewer. Play, Previous, Next event and the timeline range never issue moves to the guest. A marker tracks the current event. Playback compresses delays longer than one second. Restart during recording offers the previous run on the next load without enabling a new recording. Clear clip drops the current clip.

- Player host events have separate tags for recording, actual start, automatic tick, manual next tick, input, alarm, seat change, settings, restart, pause, resume, restore, stop and interruption. An explicit Step creates one manual event per subscribed interval. An automatic timer keeps its own interval. Repeated steering stays an input. Holding a flight control can attach multiple actions to one tick.
- The existing Midway and classic game registries gate the feature. The programmable CHIP-8 utility is excluded. Joining a paired game stops the local recording. Changing app instance interrupts it. Locking the player on account change clears it.
- Asteroids and Pacifism use copied numeric geometry. Bricks and Paddle Ball store numeric ball and paddle locations and a brick occupancy mask. The existing atlas draws a passive canvas without a send handler. Uploaded pilot pixels are intentionally absent. Other supported games show an event timeline. Unrecognized controls become an action marker. Neither raw text nor arbitrary game objects enter a clip.
- The current clip lives in memory unless explicitly saved. A host Restart can transfer an active clip through an account-scoped sessionStorage key. The next load consumes and removes it, accepting a maximum age of 90 seconds. A failed navigation can leave the item in tab storage until the next read or tab closure. An unverified scope skips transfer. Private app backups, scores and offline exports do not receive the clip.

## Verification and limits

`player/run-trail.mjs` exports six functions: `actionFor(id, key)`, `geometry(id, state, view)`, `boardFor(id, s)`, `deviceClips({ id, account, version, bytes, verify }, store = clipStore)`, `createTrail(id, clock = () => performance.now())`, and `mountTrail({ id, after, source, scope, illustrate, suspend, device })`. Fleet should run `node --test player/run-trail.test.mjs` in pkgs/id-explorer (9 named tests total). The original five named test oracles cover lifecycle tags, ignored inputs before consent, private-field filtering, numeric board reconstruction, handoff expiry, corrupt storage, and overrun. Browser verification still needs staged Wasm. In Bricks, open Game replay, record while waiting at Start, Step, Start, move, pause, resume, stop and review. Compare single-frame controls with the live board. Repeat in Pacifism with a private pilot and in a turn-based game with a text command. Check that a paired session suppresses recording and an account change clears the clip.

The current ceiling is 4,096 frames or 1,500,000 serialized ASCII characters plus the envelope. The earlier threshold wins. At 40 events per second the count limit allows about 102 seconds. A control group keeps at most 16 labels and geometry keeps 64 entities per collection. The current viewer redraws a linear time strip for each displayed event. A tenfold increase should use incremental strip rasterization, typed numeric deltas and bounded IndexedDB chunks with a separate opt-in retention control. Measure median and p99 frame cost with idle, held and mixed input first. Cross-host verification requires per-game state codecs, exact clock and random seeds, validated replay and an explicit authorization path. This viewer offers a visual action history only. It cannot establish score validity, replay unrecorded peer actions or reproduce every private rule or setting. Track those gaps under #27664.

## Keep a replay on this device

Review goals for #27664

- Check explicit saving, playback after reload, separate restart and deletion, and lack of uploads.
- Prevent a different ID, game, build, stale tab, paired player or corrupt row from opening a clip.
- Preserve the current run and the last complete save when verification, quota or a transaction fails.

**Game replay → Record → Stop → Save to device.** One slot belongs to this ID, app, catalog version and SHA-256 of the loaded game binary. **Watch saved** opens the passive viewer without replacing the current clip. **Delete saved** asks for confirmation. Saving into an occupied slot is refused. Clearing or restarting affects only the current clip. A brief restart handoff lacks a binary digest and cannot be saved. The controls appear for solo play under a resolved Launchpad or device ID. Anonymous, unverified, paired, portable and shared Pacifism replay sessions have no durable controls.

The player checks the active ID before accessing IndexedDB and before displaying saved frames or committing a confirmed deletion. Those ID checks can require connectivity. Switching accounts locks the old session. A hidden tab cancels pending viewing. No automatic lookup, upload, backup or export includes these clips. Each copy uses the same bounded game-specific projection as the temporary handoff. A separate database, `id-solo-replays`, keeps this data out of the progress outbox. `run-trail.mjs` exports `actionFor(id, key)`, `geometry(id, state, view)`, `boardFor(id, s)`, `deviceClips({ id, account, version, bytes, verify }, store)` (enforcing `^u-[a-f0-9]{64}$` accounts and excluding `chip8`), `createTrail(id, clock)`, and `mountTrail({ id, after, source, scope, illustrate, suspend, device })`. A single transaction prevents stale deletion and accidental overwrite.

This is browser storage, readable by anyone with access to the same browser profile and origin. Use a private device. Browser cleanup, eviction and storage failures can remove or prevent saving a copy. There is no cross-build browser yet. Old versions can leave inaccessible rows until site data is cleared. Track per-ID storage management, per-build cleanup and measured projection cost near the cap under #27664.

The four additional tests in `run-trail.test.mjs` check opt-in storage, owner changes, binary isolation, reprojection, corrupt rows, concurrent writes and quota failures. `node player/trail-smoke.mjs` exercises a separate fake ID provider and real IndexedDB on loopback after the Bricks checks. Verify the real hosted ID flow separately with two accounts and a device ID, including sign-out, blocked storage and a private browser session.
