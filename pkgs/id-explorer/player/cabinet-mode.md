# Super player presentation

A first-party cabinet launches `/try/player/?app=bricks&cabinet=1` in the hotel frame. Keep the app ID first for the optional offline collection. The player changes its layout only when framed, with a single cabinet flag and no explicit peer override. The hotel owns the title, fullscreen request and exit. Direct player links keep their ordinary navigation. Invitations, storage scopes, account-change locks and peer routing retain their existing checks.

The play view gives the board the available area above the controls in portrait, or beside them on a wide screen. Timed games open at Start, with separate Pause, Resume and Step. Options reveals session tools, audio, text mode, checkpoint controls and replay when supported. Opening it pauses a running solo clock. Returning to the game restores keyboard focus. Resume is explicit. Another player's live match is never paused by this menu. A visible offline mark identifies the temporary anonymous edition.

The garden uses its dedicated shared board. Only the display flag is recognized in addition to its usual plot parameters. An explicit destination still prevents automatic public fallback. The player worker handles only an approved app and the exact optional cabinet suffix on a network failure. It still refuses seeded games, extra parameters, private profiles and HTTP denials.

## Verification

On Fleet with Node 24, Playwright and CHROME_BIN set, run from pkgs/id-explorer.

```sh
node --test test/cabinet-cache.test.mjs
node player/fixture-midway.mjs
MIDWAY_STAGE=starter-stage.cabinet node player/cabinet-smoke.mjs
```

The fixture stages Bricks and Switchback and fetches their published binaries. The isolated Chromium test opens a normal frame and then checks cabinet mode at 320×490, 740×275 and 390×790. It exercises pause, options, focus return, explicit download, offline single stepping, denied storage access and collection removal. This check covers the iframe dimensions themselves. Physical touch testing and completing every game are separate checks.
