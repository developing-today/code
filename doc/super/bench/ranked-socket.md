# S4.14 · Ranked Rally without WebRTC

Run from the repository root using Node 22.13+ or 24 with the regular
`pkgs/id-explorer` dev dependencies installed. No production bindings,
browser, credentials, accounts or external URLs are needed. Allow about
30 seconds on an idle runner. Capture the commit SHA, Node version, exit
code and the script's JSON result together.

```sh
git rev-parse HEAD
node --version
node doc/super/bench/ranked-socket.mjs
```

The script bundles the checkout's [SuperWorld](../../../pkgs/id-explorer/super/world.mjs)
in memory. It connects two actual WebSockets via local Miniflare dispatch
and exercises workerd with a disposable SQLite Durable Object. Two random,
in-memory sessions provide synthetic signed-in identities at the boundary
where Launchpad normally resolves the account. No fixture identity lookup
is added to the release Worker. The client and Worker both reject environments
exposing peer connection or RTC data channel constructors.

## Pass criteria

1. Each socket receives the expected signed account digest. The observer
   sees the player and the accepted turn in a fresh official room.
2. The [cabinet input encoder](../../../pkgs/id-explorer/super/scores.mjs)
   sends 96 ordered batches over 24 real seconds. At ticks 15, 720 and
   1440 the observer sees the exact server simulation snapshot. No player
   frame supplies ball state or the spectator view.
3. The player releases the turn with zero points. Both sockets must see the
   same positive server-computed score, board row, player tag and next turn.
4. A new workerd instance reading the same temporary storage must return
   that board and turn to the observer. The script exits successfully and
   prints one JSON result. Storage is removed on exit.

The normal server timing and lease checks stay enabled. A runner stall can
make a turn ineligible, particularly a gap over 1,250 ms. Preserve that
failure and investigate scheduling before retrying. Do not relax the clock.

This covers the shared, opt-in Rally ranking path in local workerd. It does
not exercise browser login, production network latency, voice or video,
unrelated games or Super's personal offline leaderboards. The Node client
and server use the same physics module, so the check establishes transport,
authority and persistence without independently validating the physics.
