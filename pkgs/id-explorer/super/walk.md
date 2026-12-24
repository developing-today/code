# Walking to a point

Enable click-to-walk in Super’s controls. Tap open floor to walk to a location. Tap a chair or a cabinet to approach it and use it once. The path is dotted and the ring marks the intended stopping point. A new destination replaces the previous one. Use the stick or arrow keys to take over at any time. Run speeds up an approach. Open a gate before requesting a route through it.

With click-to-walk enabled, open the menu and choose **Walk to…** to find reception, the music desk, bar, jukebox, shop or a game by cabinet number and title. Use the pad or keyboard to interrupt a walk. On arrival the selected fixture opens automatically. A closed arcade disappears from the list, and a changed game cancels the trip. The directory only lists public hotel amenities.

## Integration contract

[walk.mjs](walk.mjs) accepts a point in world coordinates. Transform the pointer with the camera that drew the frame. Only submit a primary tap, excluding pinch, drag, canceled and HUD gestures. Clear any pending walk on blur, manual actions, menus, chat, travel, route validation or changes to the setting.

Each animation frame gets a movement vector through `steer(dt,input)`. Pass this vector to [movement](play.mjs) with the ordinary collision set. The route never sets the player's position or jumps obstacles. Controller inputs take precedence. The optional target callback uses the selected fixture, even if another seat is also nearby. Under the normal action rules an unopened tube still needs initialization. An iris requires an approach to the circle itself.

The personal [journal](history.mjs) records click-to-walk start, cancellation and arrival as input events. The requested point is an offset from the feet in dx and dy. This keeps the sampled x and y available to replay the actual route. The world still receives ordinary motion samples and independently validates movement and shared fixture edits.

## Verification and limits

Run `node --test super/walk.test.mjs` from pkgs/id-explorer on Fleet. The tests use real furniture, movement, warehouse generation and route validation. They cover the west approach around reception, one cabinet launch, chair selection and release, manual takeover, retargeting, a newly closed shutter, changed machines, an unreachable fixture, the warehouse entrance and an iris in district coordinates two billion.

## Longer walks (#27935)

The planner accepts a destination within 230,400 world pixels online or 23,040 when disconnected. Losing the connection ends an extended walk before another automatic step. Hotel doors and open lanes form a small graph. A trip to the shop from reception goes around the east end of the bar wall. The freight passage connects to warehouse lanes at the origin. Each district offers a clear vertical center and a horizontal aisle 112 px north of its middle, or south at the northern limit. These are route hints only. The player still moves normally through each section. The dotted path and ring preview the current section, then advance to the next one.

The route retains the hotel portals and generates each warehouse turn as the player approaches it. Only the current section generates neighbors, including during a walk near district two billion. Each refinement uses a local grid with 16-pixel steps and a 384-pixel margin. The 65,536-cell ceiling bounds the three typed arrays to 832 KiB combined, before heap entries, scene references and path objects. No section spans more than 4,096 pixels. Shortcuts respect the avatar's collision radius plus steering clearance. There is one stall retry and a 30-second deadline per section. A changed shutter, rail or gate invalidates the current section. A changed title ID, seed or launch URL cancels cabinet activation.

Long paths may be slower than travel by tube. A tap near a wall never requests an extended tour just to reach the other side. The graph uses fixed entrances and a bounded search. It can miss narrow gaps and cannot promise a shortest path. Other visitors do not block paths. Walking farther does not raise the offline transport's pending movement limit. If an offline trip exceeds that limit, reconnect requires the existing confirmation or correction flow.

The additional Fleet cases exercise the bar and service openings, sampled traces with the server validator, mixed hotel and warehouse travel, manual override, changed deals and requests up to 230,400 pixels with a bound on district queries. Measure p95 and p99 across section refinements on small phones with a 10 ms target, then 1 ms. Persist validated motion chunks before allowing longer offline paths.

## Implementation contract (`walk.mjs`)

- **Exports**: `clickWalk(api, tube, interact)` returns `{ go, steer, cancel, draw, active }`; `destinations(api)` returns `{ section, label, go(walker) }` entries across the 6 public kinds `['desk', 'music', 'bar', 'jukebox', 'shop', 'cabinet']` (`section`: `'Arcade'` for cabinets, `'Hotel'` otherwise; cabinet label `(o.slot + 1) + ' · ' + o.game.title`).
- **Grid & routing constants**: `cell = 16`, `margin = 384`, `reach = 23040` (offline), `onlineReach = 230400`, `last = 2147483647`, grid ceiling `n <= 65536` cells, direct local-route threshold `d <= 1152` (with `d <= 128` short-wall tour guard), `leg()` waypoint cap `distance(p, q) <= 4096`, octile A* heuristic, and 12-waypoint straight-line shortcut lookahead. The hotel portal graph connects 10 fixed door edges across 10 zones (`warehouse`, `back`, `arcade`, `atrium`, `reception`, `bar`, `den`, `north`, `hall`, `south`).
- **Interaction & steering bounds**: `usable(p, o, objects)` requires `distance(p, o) <= 24` for `iris`/`tube` and `gap(p, o) <= 42` for other fixtures with no intervening solid along the segment. `steer(dt, input)` moves at `speed = dt * (input.fast ? 278 : 155)`, uses `tolerance = Math.max(1, (p.drunk || 0) * speed * 0.36)`, triggers one stall retry when `stall > 0.32` s (`d >= last - 0.01`), and fails a section if `elapsed > 30` s.
- **Test coverage**: `super/walk.test.mjs` runs 19 named tests covering reception/arcade/warehouse routing, shutter/cabinet invalidation, directory entries, `#27935 route oracle` (230,400 px online walk + disconnect stop), `Door oracle` (tap/X and continuous gamepad door edits), `Reception oracle`, and `Shared trace oracle`.
