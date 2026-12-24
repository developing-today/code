# S14.9 · Guest reconnect browser check

From pkgs/id-explorer run `node super/resume-smoke.mjs`. Use Playwright Chromium or set CHROME_BIN to select an installed browser. This standalone test uses a fresh guest profile on loopback and a temporary SQLite-backed SuperWorld. It stages the shipping Super worker, marks and graph codec in memory, requires a controlled offline navigation and observes actual WebSocket frames. It uses no production URL, credentials, replayed server messages or browser clock adjustments. Existing online and signed-in suites are independent.

1. Walk to a confirmed checkpoint. Disconnect, move toward the cards, and require at least two provisional samples in localStorage. Reload offline with the worker and check the exact provisional endpoint. Reconnect and compare every submitted sample with the stored tail. Only an exact receipt can replace the checkpoint.
2. Disconnect again. Change only motion.points in this disposable guest’s local snapshot. The proposed route crosses the solid north wall at Reception and returns near the card table. Its speed checks must pass without obstacles and fail with the real collision model. Reload and require a server recovery message for the previous checkpoint.
3. Check all three warning clauses. Choose **Stay offline**, drop the socket and wait for a replacement welcome. Verify the recovery flag is still saved, the reset control is visible and the predicted avatar remains in place. Shuffle the cards locally and attempt chat. Neither an edit nor a chat frame may be sent.
4. Reopen the warning and choose **Return online**. Check the approved position, cleared recovery flag, empty pending tail, original guest ID and restored deck. The next deliberate shuffle must produce the first accepted shared revision.

The test saves screenshots named super-resume-offline.png, super-resume-warning.png, super-resume-local-deck.png and super-resume-confirmed.png under target/fleet-output. A failure saves the last HUD and screen where available. This test neither evaluates account-switch behavior nor measures production latency.

## Script contract (`resume-smoke.mjs`)

- **CLI & environment**: Rejects any positional arguments (`process.argv.length !== 2` throws `Error('Usage: node super/resume-smoke.mjs')`). Honors `process.env.CHROME_BIN` to select Chromium.
- **Artifacts & timeouts**: Captures `super-resume-offline.png`, `super-resume-warning.png`, `super-resume-local-deck.png`, `super-resume-confirmed.png`, and on failure `super-resume-failure.png` under `target/fleet-output` with a `10000` ms (`10 s`) timeout per screenshot.
- **Emitted PASS stages**: Emits 3 `PASS` stages: (1) offline reload and exact receipt for real samples, (2) rejected wall crossing, warning, Stay offline, and no public writes, and (3) original checkpoint restored, draft discarded, and first deliberate shared edit at revision `1`.
