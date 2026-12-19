# Walking to a point

Enable click-to-walk in Super’s controls. Tap open floor to walk to a location. Tap a chair or a cabinet to approach it and use it once. The path is dotted and the ring marks the intended stopping point. A new destination replaces the previous one. Use the stick or arrow keys to take over at any time. Run speeds up an approach. Open a gate before requesting a route through it.

## Integration contract

[walk.mjs](walk.mjs) accepts a point in world coordinates. Transform the pointer with the camera that drew the frame. Only submit a primary tap, excluding pinch, drag, canceled and HUD gestures. Clear any pending walk on blur, manual actions, menus, chat, travel, route validation or changes to the setting.

Each animation frame gets a movement vector through `steer(dt,input)`. Pass this vector to [movement](play.mjs) with the ordinary collision set. The route never sets the player's position or jumps obstacles. Controller inputs take precedence. The optional target callback uses the selected fixture, even if another seat is also nearby. Under the normal action rules an unopened tube still needs initialization. An iris requires an approach to the circle itself.

The personal [journal](history.mjs) records click-to-walk start, cancellation and arrival as input events. The requested point is an offset from the feet in dx and dy. This keeps the sampled x and y available to replay the actual route. The world still receives ordinary motion samples and independently validates movement and shared fixture edits.

## Verification and limits

Run `node --test super/walk.test.mjs` from pkgs/id-explorer on Fleet. The tests use real furniture, movement, warehouse generation and route validation. They cover the west approach around reception, one cabinet launch, chair selection and release, manual takeover, retargeting, a newly closed shutter, changed machines, an unreachable fixture, the warehouse entrance and an iris in district coordinates two billion.

The local planner accepts a destination within 2,304 world pixels. It searches an eight-direction grid with 16-pixel steps and 384 pixels of detour space around the segment’s bounding box. It inflates solid footprints by 12 pixels for a 10-pixel collision gap and a steering margin. A path can miss a narrow opening or require an intermediate tap for a long detour. There is one replan after a stall and a 30-second timeout. On a failed route, move closer or use the stick. Other guests do not block paths.

For a tenfold increase in range, plan through a graph of room doors and warehouse lanes first, then refine each visible section locally. Invalidate individual sections when their shutters change. Keep the action tied to the original cabinet identity and recheck at arrival. Measure worst-case tap latency, route memory and clearance on the smallest supported phone before increasing the search window.
