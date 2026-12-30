# Choosing a live session

Use [Launchpad’s session filter](https://id-launchpad.developing-today.workers.dev/try/store/?apps=1&mode=replay) to find an app, then open its preview and expand **Who runs it and what can I check?**. An app can have several answers. Only reviewed built-in routes with a matching release version get these descriptions.

## What a replay tells you

A pure step computes the same next state from the same previous state and inputs under a fixed ruleset. A host is impure when it observes a clock, reads a device, receives messages or writes storage. The host can turn these observations into explicit inputs. Anyone who has the same reducer can then check the result of those inputs. To establish that a reading or a meeting actually occurred, you still need evidence from outside the reducer.

A snapshot is useful for resuming. A hash lets you check bytes against a known value. Neither supplies the missing actions. A replay made by one participant can omit an input, choose a favorable start or present a different history to each viewer. These recordings are unsigned. The replay checks do not enforce fairness, ratify a leaderboard or provide consensus.

| Mode                          | Rules and effects                                                               | What another person can check                                                      | Where trust remains                                                                  |
| ----------------------------- | ------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| Driftline solo                | Local Roc guest with an external clock and controls                             | Re-run the applied batches on a fresh instance of the same Wasm                    | Identity, real elapsed time and whether the recording covers the entire play session |
| Driftline paired tabs or Iroh | Inviting browser orders both input streams and runs the guest                   | A guest can load the host’s file and independently reproduce that history          | Host selection, timing, votes and omissions. Live guests receive snapshots           |
| Driftline cloud room          | Cloudflare runs the same guest and owns the room clock                          | Browser snapshots show what the server reported                                    | Server controls inclusion and ordering. Clients have no full recording               |
| Beacon Sprint                 | Per-pilot integer physics at 240 Hz. Other boats and lights are external        | Check one pilot’s ticks, sector, route and result. Race the verified ghost locally | Real-time pacing, other sailors and every shared claim                               |
| Free Sail on Cloudflare       | A sector owner accepts reported poses and saves lights                          | A client can validate the format and reconstruct its current view                  | Service availability, completeness and participants’ reported locations              |
| Free Sail on Iroh             | No referee. Peers gossip positions and merge 16 beacon bits per sector by union | Check the merge and converge when connected peers exchange their facts             | Unsigned claims, availability, partitions and in-memory retention                    |
| Shared board games            | Host orders moves. Both peers execute commands                                  | Compare results during play and re-run a bounded continuation where offered        | Host order, initial seed and withheld commands                                       |
| Checklist and Notebook        | Local edits, optional private Cloudflare graph checkpoints                      | Check that the snapshot belongs to the app and verify the referenced bytes         | Authorship, any edits between copies, retention and availability                     |
| Bloom Commons                 | Server serializes concurrent changes                                            | Read confirmed plot state                                                          | Server ordering, day boundary and persistence                                        |

Iroh is a transport. A peer-hosted game can have one decision maker even without a central service. In a mesh the peers themselves merge the shared state. Browser Iroh can use public relays in either case.

## Play and check a run

1. Open [Free Sail](https://id-launchpad.developing-today.workers.dev/try/reach/#free). Choose **Offline**, **Cloudflare** or **Host Iroh** under **Crew & ship**. Share only a meeting link or a private invitation with the intended crew. Everyone should start in the same sector to cooperate.
2. Start **Beacon Sprint**. Tap lights on the small chart or steer with the directional controls. Each sprint starts at the same point in your current sector. The gold marker favors missing crew lights. The chart distinguishes the crew’s cumulative lights from the ones you have tagged personally during this run. Split the rows between pilots or try to beat a previous time. The sprint ends when you tag all 16, reach 60 simulation seconds or choose **Finish**. Your ordinary voyage resumes.
3. In **Crew & ship**, download the last run. Import it on another device and start in that sector to race the white ring on the chart. Short runs are marked partial. The ghost cannot light a beacon, change a score or send a pose. A different device can replay the file offline.
4. In [Driftline](https://id-launchpad.developing-today.workers.dev/try/live/), play solo or invite a peer. Open the replay panel and choose **Verify and download replay**. A recipient can check the file in that panel. The verifier fingerprints the installed Wasm, starts it from scratch and compares snapshots at the start, every 64 guest calls, on both sides of restarts and at the end. It never installs a snapshot or runs code from a file. The recorder stops after 4,096 applied calls or when it reaches its size limit. If the session outgrows that budget, the app disables export.

## Use the shared runtime

- Use [LiveSession](session.mjs) for the two-seat Roc guest ABI. Its 25 Hz default belongs to the game rules. It samples held controls and short taps, ages idle controls and bounds catch-up. Enable recording only on a host with the actual build digest. The tap sampling step makes a log of raw incoming packets insufficient for replay.
- Use [defineLane](lanes.mjs) for independent motion, drawing, instrumentation and other streams of integer inputs. Pick a versioned rules ID and change it whenever the input mapping, initial state, tick rate or step semantics change. Set `source` to `controls` or `observations`. The app selects the trusted definition. A recording file contains data only.
- A definition provides `init(seed)`, `apply(state, value, count)`, `read(state)` and optionally `done(state)`. Keep all mutable state inside the lane. Encode every relevant output in a fresh result value. A reducer must behave identically across batch boundaries. If it ends mid-batch, return the number consumed. Record only deliberately selected inputs, never credentials, invitation URLs or general keystrokes.
- Call `start(seed, now, budget)` on a monotonic clock, then `advance(now, input)`. Budget is per host callback. Hidden tabs pause the sprint, and long stalls lose excess time instead of causing an unbounded catch-up burst. Read `clock.dropped` separately. The run captures executed ticks. Its wall-clock duration is unverified.
- For an impure sensor or service, sample outside the reducer and retain each accepted quantized reading. Replaying integrates the supplied values without reading a sensor again or repeating external writes. See the [meter test](../test/reach-sprint.test.mjs). If a service withholds its source data, describe its result as server-reported.
- For an offline check use `verify(receipt)` on that same trusted definition. Validate file sizes before parsing. Verification returns an isolated lane. Send effects such as writes and messages only from the live host. Sprint receipts contain the sector, run-length encoded steering, tick count and final state.

## Scale and limits

The ocean has 4,096 sectors. A public sector accepts 128 active boats and up to 256 sockets including viewers. It rotates visible samples of up to 64 boats. A client uses one socket and sees up to four sectors. A sector shares at most eight upstream subscriptions. Private peers have at most eight neighbors. Positions travel two edges. Light updates can propagate farther because each bit can be learned only once.

Each sprint simulates its own pilot. The network carries coalesced positions and beacon reports. It does not run a 240 Hz global lockstep clock. Public positions normally wait for an echo and a send interval. Do not use these reports alone for a collision referee or a competitive prize.

On an ordered Cloudflare socket, `watch: true` requests nearby views. With `patch: true`, a full roster starts the stream and a later packet can refer to the preceding view key. A changed entry includes its roster index, color, heading and sector-relative coordinates. Changed membership, a rotated roster, a missing neighbor or a late join forces a full update. A bad base or malformed patch discards the connection before changing the last view. Reconnect to get a new full snapshot. Legacy viewers still receive complete views.

The [load driver](../test/reach-load.mjs) runs against disposable workerd and SQLite. Compare `--players 4096 --sprint` and `--players 4096 --patch`. It checks every four-sector view after six synchronized waves, runs 30 seconds of steering, drains outstanding updates, then verifies each published pose and terminal state one tick at a time. Use the reported simulation rate, skipped ticks, payload size, echo latency and final convergence time together. The driver uses synthetic controllers on loopback. Production capacity requires separate measurement.

## Implementation surface

- **`live/lanes.mjs`**: Exports `defineLane({ id, hz, duration, limit, source, init, apply, read, done = () => false })`.
- **`live/session.mjs`**: Re-exports the two-seat session runtime from `../../id/examples/roc-web-wasm/web/live-session.mjs`.
- **`live/races/course.mjs`**: Exports the 4 race course definitions in `events` (`summit-circuit`, `powder-gates`, `windward`, `skyline-roll`) alongside `clip(a, l, h)`, `race(id, stage = 1)`, `bend(s, z)`, `result(s)`, and `step(s, dt, axis, action, brake)`.
- **`live/stage.sh`**: Enforces `Usage: bash live/stage.sh ./starter-stage.<id>/try` (exiting `2` on invalid arguments), stages `live/races/*`, `live/live.mjs`, `live/live.css`, `live/run-replay.mjs`, `live/session.mjs`, and `live/controls.mjs`, builds `live/driftline.wasm` with `--wasm-memory=8454144`, and emits `driftline.download` via `roc_kit_build.live_page`.

## Fleet Schedule & CI References

Automated verification and fleet delivery schedules for `pkgs/id-explorer` are tracked in the central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [fleet-delivery.yml](../../../.github/workflows/fleet-delivery.yml) — scheduled twice hourly at `7,37 * * * *` (UTC).
