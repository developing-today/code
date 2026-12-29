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

## Updating an older collection (#27954)

While online, open a supported public game, choose Options and press **Update offline games**. Keep the game open until the collection is ready. The update downloads the complete collection without credentials. It verifies the new release before replacing the existing entry. If the network fails or the bytes disagree, retry when connected. Removing offline games remains a separate action. An update changes the viewer for the next offline launch and cannot recover input events that an older version never recorded.

The Chromium fixture narrows the cached game list to Bricks, serves a corrupt download and plays Bricks offline. It then reconnects, updates in place and opens Switchback with the server unavailable. This exercises the existing cache format. It does not certify every historical bundle.

For a migration run, set `MIDWAY_PREVIOUS_STAGE` to a different release directory containing `try/player/cabinet-sw.js` and `try/midway.download`. The current online player opts in through the prior worker, then registers the current worker in the same profile. Chromium compares the cached bytes with both releases, plays the original Bricks offline after a corrupt update, checks storage isolation and verifies a successful replacement and Switchback replay.

The following commands run on a clean Fleet runner from `pkgs/id-explorer` with the usual dependencies and `CHROME_BIN` installed. They rebuild the viewer from the first offline release (#27754), using the same public games as the current two-game fixture. This exercises the old packaging, controls, storage and script policy without requiring an archived production Wasm payload.

```bash
set -e
node player/fixture-midway.mjs
old=ba4024aedd6500d9d3abc2bb0889c87dfa589a26
git init -q .prior
git -C .prior remote add upstream https://github.com/developing-today/code.git
git -C .prior fetch --depth=1 --no-tags --filter=blob:none upstream "$old"
git -C .prior checkout -q FETCH_HEAD -- pkgs/id-explorer/{offline-player.mjs,midway-release.mjs,community,player,src/packaged.json} pkgs/id/examples/roc-web-wasm/web
(cd .prior/pkgs/id-explorer && node player/fixture-midway.mjs)
MIDWAY_PREVIOUS_STAGE=.prior/pkgs/id-explorer/starter-stage.cabinet MIDWAY_STAGE=starter-stage.cabinet node player/cabinet-smoke.mjs
```

## Implementation surface

- **`midway-release.mjs`**: Exports `writeMidway(dir, games, modules)`, which gzips each game's Wasm payload at level 9 (round-trip verified with `gunzipSync`), bundles `player/player.mjs` as a minified esbuild IIFE with `MIDWAY_EDITION = { catalog, wasm, compression: "gzip" }`, inlines `player/player.css`, `player/boards.css`, and `community/audio.css` alongside a strict CSP (`default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'`), enforces a 25 MiB (`25 * 1024 * 1024` bytes) asset limit, writes `midway.download`, and appends `const release = { games, digest, script }` (SHA-256 byte array and base64 inline script hash) to `player/cabinet-sw.js`.
- **`offline-player.mjs`**: Exports `offlinePlayer(html)`, which strips online-only resources (public replay library link, stylesheets, favicon, skip-link, module script, `<aside data-public-room>`, replacing `#offline` with `<span id="offline" hidden></span>`) and throws `"External Midway resource"` if any `href=` or `src=` attribute remains.
- **`player/cabinet-sw.js`**: Uses cache `id-player-midway-v1` and source `/try/midway.download`, retires older `id-player-midway-v<N>` caches on activation, handles same-origin `"keep-midway"` MessageChannel requests with SHA-256 digest verification, and intercepts only failed `GET` navigate requests to `/try/player/` matching `/^\?app=([a-z0-9-]+)(?:&cabinet=1)?$/` for games listed in `release.games`, returning an opaque sandboxed response (`sandbox allow-scripts; default-src 'none'; script-src 'sha256-<hash>' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'; frame-ancestors <origin>`).
- **`player/fixture-midway.mjs`**: Stages `starter-stage.cabinet/try/player` with `bricks` and `switchback` from `src/packaged.json`, copies `midway.mjs`, `renderer.mjs`, `runtime.mjs`, `live-session.mjs`, `run-replay.mjs`, and `styles.css` from `../id/examples/roc-web-wasm/web/`, fetches `club/openings.mjs` and both Wasm binaries (validating Wasm magic `0x0061736d`), and invokes `writeMidway(dir, games, modules)`.
- **`player/player.mjs`**: Exports the player UI and semantic-surface helpers `shouldHideCommandLine(appId)`, `cleanSemanticStatus(text, appId = "")`, `dedupeSemanticSurface(root, appId = "", opts = {})`, `serializePastebinCommands(text, title = "")`, and `isNarrowViewport(width)`.
