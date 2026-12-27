# Super phone acceptance plan

December 18, 2026 · Parent #27657. Start at reception as a guest, use the public origin, then use two isolated profiles for shared edits. Compare upstream 7ef0c1a90cc6, which includes the newer backroom, warehouse and game changes. Keep all existing checks for the hotel. This adds five review areas to the original 289 requirements.

| Case        | Acceptance                                                                                                                                               | Required evidence                                                                                                   |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| P1 · #27926 | Keep the avatar and name visible, frame the desk approaches, transition through the west door, track fast transit and reframe on rotate. Preserve north. | Projection tests at three zoom levels, portrait and landscape captures, doorway and ride checks                     |
| P2 · #27927 | Steer and jump at once. Offer run by hold, toggle or stick edge, swap hands and choose control size. Do not keep running after a cancellation or dialog. | Two-pointer input, persistence, small viewport bounds and keyboard checks                                           |
| P3 · #27928 | Default to nearby action. Opt in to tap walking, show destination, reach an object using normal steps and cancel on manual movement.                     | Real floor collisions, validation, blocked route and reload checks                                                  |
| P4 · #27929 | Fill the viewport with the selected game, suppress unrelated site controls, preserve the save context and restore the hotel on exit.                     | Player, direct games, native games and offline startup. Verify return position, ordinary non-arcade use and escape. |
| P5 · #27930 | Sit on the selected cushion, show bent legs to another visitor, stand on input.                                                                          | Observer and local checks, forged and out-of-range seat refusal, artwork and boot positions                         |

## Controls

Open Settings with the gear or Hotel menu. Click or tap to walk lets you touch a destination or an object to use on arrival. Drag the pad or press a movement key to cancel. The movement pad can be hidden independently of the action buttons. Run by holding the button and sliding to Jump, tapping to toggle or moving to the edge of the pad. Camera choices are Wide, Auto and Close.

A cabinet takes over the viewport. If the browser allows full screen after a direct gesture, Super can hide the browser bars too. The top rail lets you change this or return to the hotel. A walking arrival may lack browser permission for native full screen. The full-window layout stays active.

## Remaining checks

These checks target Chromium and the Worker. Hardware Android WebView, iOS safe areas, physical gamepads, assistive technology, long sessions, all game endings and older cached editions each require their own evidence. The server awards each cushion to one live visitor. Offline seating is tentative until the server validates the route and seat. A competing or unreachable claim clears `seat` (and `emote` when occupied) so the second player stands; when the client supplies a safe-integer `seatRequest`, the Worker replies with `{ type: 'seat-denied', request, reason }` where `reason` is `'occupied'` or `'unavailable'`. See [walking limits](walk.md).

## Connection changes (#27665, S3.22)

Sync-state markers are opt-in per socket: joining with `syncState: 1` enables `syncState` fields (`'live'` on welcome presence, ordinary poses, and state edits; `'offline-authored*'` on accepted nonempty catch-up poses), while sockets without `syncState: 1` receive legacy payloads without the field. A guest sending a buffered route after reconnect (`catchUp: true` with nonempty `points`) asks for catch-up validation within the 15-second post-join replay window (`replayUntil`, extended across 128-point `more: true` continuations); the Worker stamps accepted nonempty catch-up poses as `'offline-authored*'` and the next live pose or tube action clears that marker. A client cannot select its own sync state. The catch-up hint describes the path through the client and does not prove a disconnection. The server checks the same tick, speed, wall and anchor rules for both paths.

After a disconnect, cached people stop moving. A remembered live marker cannot override local offline status. A starred pose stays starred. Older servers without the field still work. Use the SQLite and browser transport cases in world.test.mjs and the artwork checks in art.test.mjs.
