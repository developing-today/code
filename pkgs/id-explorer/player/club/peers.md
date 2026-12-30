# Midway peer play

An invitation connects two browsers playing the same game. Open **Play with a friend** under the game controls, choose **Pair tabs** or **Host Iroh β**, then copy the invitation. The guest opens the link and selects **Join in this tab** or **Join via Iroh β**. Keep both pages open. Unused invites expire in five minutes. After disconnecting, the host can invite a friend to continue the round.

- Local mode pairs two tabs on the same origin and in the same browser profile through BroadcastChannel. A private window or a different device will generally need Iroh.
- Iroh mode creates an ephemeral endpoint in a dedicated worker. Both browsers need a secure context and outbound WebSocket access to relay.security.cab for new games. Older invitations use their original n0 relay. The browser connection is peer-to-peer QUIC over a relay. The peers have no direct UDP path. Relay operators can observe connection metadata. This beta uses shared, rate-limited infrastructure intended for small tests. The host should use a trusted friend and share only a casual game.
- A peer invite grants participation to its holder. Peer endpoint IDs are temporary and distinct from Launchpad account IDs. Guest input requires validation by the game. An invitation is neither an account credential nor a verified ranking.
- The download has no internet multiplayer. Playing locally or selecting a game does not load the Iroh runtime.

## Public games

From a supported hosted game, open **Play with a friend · Public games** and expand **Public games**. Select **Find games** to read up to 50 compatible offers. If a directory selector appears, choose the host to browse. Tap **Join** on one seat to connect. The short label is part of a temporary endpoint ID. It does not establish account identity, skill or leaderboard trust.

Sign in and select **Host publicly** to open one fresh seat on your own site. This sends a temporary public Iroh ticket, game and version to your site's directory. Anyone can take that seat. Both sides send the name Guest. **Leave** withdraws the offer and restores local play. Listings renew every 25 seconds, expire after 60 seconds without a refresh, and stop when the five-minute invite expires or a connection opens. If a tab crashes or goes to sleep, a stale listing can briefly remain. A directory restart can clear offers until the next refresh.

### Serving another Launchpad

The public graph descriptor exposes `gameRooms`. Read `GET /try/player/rooms/v1?game=tic-tac-toe&version=1` with the exact game version. A room has a `p1` ticket and relative `ttlMs`. The handshake uses `id/midway/public/1/{game}/{label}` on operator slot 4. Private and resumed invites use a different handshake and cannot join this protocol. Treat all results as untrusted. Do not store or log seat codes.

To let your deployment browse another host, set the Worker variable `ROOM_DIRECTORY_ORIGINS` to its exact HTTPS origin, for example `https://id-launchpad.developing-today.workers.dev`. Use commas without spaces or trailing slashes for up to eight origins. No external host is enabled by default. A selected `source` must match this list. Each lookup makes a single request with game and version only, rejects redirects and oversized responses, and reports failure without switching sites. Clearing the variable restores local-only browsing. This setting never authorizes deposits, account access or replication.

## Continue a round

After leaving or losing the connection, keep the host tab open. Choose **Resume in tabs** or **Resume via Iroh β**, then share the fresh invite. You can switch between the two transports. The guest explicitly joins and both sides reconstruct the last host-ordered position before enabling controls. The old invitation does not reopen the previous connection.

The host keeps the shared round's seed, starting clock and accepted moves in this tab only. The next guest will receive that history. Share it only with someone you trust. Neither player's solo save travels. **Forget round**, a page reload or starting another shared round clears it. A failed connection can be retried without losing the pending round.

The replay budget is 1,024 commands or ticks and 12 KiB of encoded moves, whichever fills first. Longer rounds remain playable but lose the resume option until the host restarts. When a player loses contact, only actions the host processed can return.

## Who controls what

The host and guest start a fresh game when both join. The host restarts rounds and controls the clock. **Leave** restores each player's previous game. Save or load a personal game before joining or after leaving.

- In tabletop games such as Lantern Boxes, the host goes first. Controls pass to the next player when the rules say so. A captured square earns another turn.
- Crank Castle and other simultaneous games divide the controls between the two players. The guest can use the second controls or the corresponding first-player keyboard shortcuts.
- Tide Lines, Glass Orchard and Loomdeep reserve seats automatically. Both colonies in Loomdeep must request a day before time advances.
- On single-player games two friends can share the same controls and solve a puzzle or complete a round together.

## Transport contract

`peerLink` in [peers.mjs](./peers.mjs) returns `send(object)` and `close()`. The module also exports `peerMode(code)` (validating codes `<= 200` chars with a lowercase game slug `^[a-z0-9][a-z0-9-]{0,79}$` and 32-hex nonce, returning `"local"` for 3-part `l1.<game>.<nonce>`, `"relay"` for 3-part `c1.<game>.<nonce>`, `"iroh"` for 5-part `i1.<game>.<nonce>.<64-hex-id>.<0..4>`, or `null`) and `publicSeat(code, game)` (validating `p1.<game>.<nonce>.<64-hex-id>.4` public directory tickets against `game` on relay slot `4` while keeping them distinct from private `#peer` links). Hosting issues a code through `onInvite`. An invite selects its own protocol and exact game. The host and guest wait for `onOpen` before sending messages. Both receive ordered JSON objects via `onMessage` and a final displayable reason via `onClose`. Send returns false if the link is unavailable, serialization fails, a frame exceeds 16 KiB or the queue falls behind. A full queue of 64 outstanding writes ends the session.

[pair.mjs](./pair.mjs) creates a separate instance of the selected game in each browser. Both players send their version and nickname. The host chooses the new seed, validates commands, orders every move and tick, and sends the sequence number, action and short state checksum. The guest applies each action and compares checksums. A mismatch ends the game. No saved positions travel between players. Both peers know the starting seed, so this protocol is unsuitable for private hands or ranked wagers.

A continuation adds `&resume=1` in the fragment. A guest must acknowledge this in the hello before the host sends any moves. Each side replays validated actions on a fresh instance and checks the resulting state. The host waits for a matching acknowledgement. A new round continues to use the original start message.

For Iroh, the code contains protocol `i1`, game ID, 128-bit room label, 256-bit host endpoint ID and relay index, separated by periods. Place the code only in the link fragment. The transport uses the explicit [relay list](./iroh-relays.mjs) and no public discovery. The ALPN is `id/midway/1/{game}/{label}`. The guest opens a bidirectional QUIC stream and sends `id-midway-1` followed by a newline. The host replies the same way. Each subsequent frame is one newline-terminated UTF-8 JSON object. Empty lines maintain connectivity. These are Midway frames. Native ID world tickets use a separate protocol.

## Packaging and verification

[stage-iroh.mjs](../../stage-iroh.mjs) checks the pinned package digest for [@daviroo/iroh-web 0.1.2](https://github.com/daviroo/iroh-web), stages its licenses and generates separate JavaScript and WASM assets using the existing esbuild dependency. The dedicated worker is the only resource whose policy permits n0 WebSockets. A connection failure never changes the selected transport.

Run [peers.test.mjs](../../test/peers.test.mjs) in the Launchpad unit suite. The separate [iroh-browser.mjs](../../test/iroh-browser.mjs) probe needs an internet-enabled Fleet runner, Chromium and Playwright. From `pkgs/id-explorer` on that runner use `node --experimental-transform-types test/iroh-browser.mjs`. The probe stages its own test player and exercises two separate browser contexts against a real relay. It checks opt-in loading, a fragmented UTF-8 snapshot, ordered moves and disconnect.

After staging the player, run `node --experimental-transform-types test/peer-continuation.mjs` for the two-tab round trip. Add `--iroh` to switch from local tabs to an independent browser context over a live relay, then return to local play. The recovery check uses actual game actions and compares the visible records after joining. The local test also checks that a fresh-game invitation cannot resume a round, that 1,024 moves replay, and that the next move keeps the game playable. It defaults to Chromium. Set `MIDWAY_PEER_BROWSER=firefox` or `MIDWAY_PEER_BROWSER=webkit` for either installed engine.
