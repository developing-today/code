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

These checks target Chromium and the Worker. Hardware Android WebView, iOS safe areas, physical gamepads, assistive technology, long sessions, all game endings and older cached editions each require their own evidence. Seats currently indicate a pose. They do not grant exclusive occupancy. See [walking limits](walk.md).
