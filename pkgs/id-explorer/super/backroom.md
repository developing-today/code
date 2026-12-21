# Super • west door fixtures

The player walks in from the arcade and sees the long pool table straight ahead. Two chairs face the chess table on the right, the empty refrigerator is further along the sink counter, and the folding desk faces an unplugged CRT. The warehouse hall stays on the left. The world renderer owns those locations, chairs and camera. This module owns the fixtures after interaction.

## Acceptance plan

| Interaction               | Oracle and quality bar                                                                                                                                                              | Status                                               |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| Pool alone or with others | One shared scoreless table. Fire in any direction, resolve cushion and equal mass collisions, pocket balls, reopen after leaving mid-shot with the same final positions.            | Implemented, awaiting Fleet and browser verification |
| Pool edit and rack        | Drag any ball, recover pocketed balls, move all to the side, settle a tight triangular rack without overlap. Keyboard/touch equivalents. No scoring or leaderboard.                 | Implemented, awaiting Fleet and browser verification |
| Chess                     | Either chair opens the same persistent board. Test starting position perft, checkmate, castling, en passant and promotion. Flip must preserve every piece, turn and special rights. | Implemented, awaiting Fleet and browser verification |
| Fridge                    | Empty shelves, light and swinging door. Toggle twice to restore initial state, including across clients.                                                                            | Implemented, awaiting Fleet and browser verification |
| Desk                      | CRT stays dark. Each key yields and releases. Check cord, outlet, mouse, pad and bin at phone width.                                                                                | Implemented, awaiting Fleet and browser verification |
| Replication               | Host provides shared records, subscribes while open and releases listeners at close. Validate inbound snapshots. Exercise two browsers and offline return.                          | Integration pending                                  |

Fixture verification is separate from verification of room layout, graph storage, operator permissions and remote transport. Tests should run through the project's Fleet dispatch.

## Implementation evidence for #27661

- `backroom.mjs` exports `backroom(kind,api)`. World records have keys `pool`, `chess`, `fridge`. The unplugged computer has no shared state. Mechanical keys produce an audio click and local motion only, with an enlarged keyboard option on touch screens.
- Pool supports tap to aim, pull back to shoot, power slider, strike button, arrow keys and manual drag or select. Every shot is resolved locally before transmission. A compact initial layout plus angle and power accompanies the final positions so a live observer can reconstruct motion and a late arrival sees the resting positions. The rack gathers all balls into a tight triangle at the right rail. The cue automatically returns after a scratch. The model ignores spin and jump shots. Maximum simulation length is 540 steps at 120 Hz, sampled every other step for drawing. For larger game variants, broad-phase spatial hashing and a worker thread are candidates before raising the step limit by 10×.
- The shared board models legal movement, checking, mate, stalemate and special moves. A flip changes table orientation only. There are no assigned sides, tournament clocks or automatic draw-by-repetition rules. The board and pool are social objects with editable client state. Server revision checks guard against stale writes. They do not adjudicate whether a move was fair.
- `backroom.test.mjs` specifies six named oracles including 20 break directions, the 8 KiB fixture budget, scratch recovery and starting-position chess node counts of 20, 400 and 8902 at depths 1 through 3. Pending end-to-end checks include simultaneous edits, opening from both chairs, closing during a break, checking the restored layout after all players leave, and touch testing the enlarged keyboard.
