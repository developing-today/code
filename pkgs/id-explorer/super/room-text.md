# Read the room

Issues #27658, #27659, #27665 and #27667. Give a visitor a short north-up account of the current room, the current interaction and nearby landmarks. Keep this local, read-only and usable without a canvas. Never expose another room through a wall. Answer on demand so a screen reader can finish speaking before the next update.

## Integration

Import `openRoomText` from `./room-text.mjs` in main.mjs and add this near the start of the hotel menu.

```js
button(root, "Read the room", () =>
  openRoomText(api, () => ({
    nearby,
    active,
    seated: !!travel.seat(),
    riding: tube.riding(),
  })),
);
```

Use the frame-local `nearby` footprint array and the current `active` reference. The adapter uses the existing modal, safety filter, room function and local mute preference. It obtains fresh state only on opening, on changing the guest-count option or on refresh. The shared modal already handles Escape, close, and returning focus. Cache the module in the public service worker shell and bump its version. No personal output belongs in the shell cache.

For an independent text client import only `projectRoom`. Pass a trusted snapshot of the current local session. Do not pass raw server records or feed this output back to a server. A terminal may send the returned ASCII string to its display. A web shell should use textContent. The projector needs no DOM, canvas, network, timer, file, cryptography or storage API.

```js
const desk = { kind: "desk", room: "Reception", x: 0, y: -110, w: 328, h: 62 };
const message = projectRoom(
  {
    room: "Reception",
    online: true,
    player: { x: 0, y: 0 },
    nearby: [desk],
    active: desk,
  },
  { maxBytes: 96 },
);
```

## Verification plan

- Check the real reception spawn and selected X action, direction ties, seat, trip, route validation, empty area, offline and distant coordinates. Reorder a full local frame and repeat it without mutation.
- Prove that untrusted free text, unknown rooms, opposite-room fixtures, oversized lists, invalid geometry, blocked, muted, private, distant and frozen peers cannot reveal identifying data. Deny on missing, throwing or asynchronous permission checks. Confirm an omitted visibility policy never reads people.
- Enforce a byte ceiling at every tested size with whole lines only. Verify bounded work on oversized arrays. Exercise the panel without an HTML parser or canvas, check focus and fresh block decisions. In a browser test keyboard opening, refresh, Escape, 200% zoom and offline reload.

## Contract and limits

- A frame contains `player`, the current `room`, optional flags `online`, `validating`, `riding` and `seated`, and at most 128 nearby footprints. Pass `active` as the same object selected by the interaction system. If no room lookup function is provided, each candidate must have a matching room field. Frames must be ordinary data objects. Lookups must be trusted, synchronous and bounded. The session host remains responsible for authorization.
- Each landmark has a fixed name. The nearest of each type wins, with a deterministic compass tie-break. Directions point to the closest part of the footprint. Positions never appear in output. Landmarks stop at 220 world pixels and X requires the current action inside 86 pixels. The summary gives up to six additional landmarks, without guaranteeing a navigable path or visibility around furniture. No hidden route appears outside its own room.
- `maxBytes` defaults to 384 and is capped at 768 ASCII bytes including line breaks. A smaller budget returns the longest prefix of complete lines. Zero returns an empty string. Negative, fractional or unsafe budgets fail. A terminal can add its transport's own delimiter separately.
- Including `people` requires explicit permission through `visible(id) === true`, a local player ID, matching room and a live session. The panel counts only if the visitor opts in for this opening. The caller supplies already visible local peers and current block decisions. Counts suppress duplicate IDs, self, hidden, private, muted, blocked, distant and travelling peers. An exception, missing policy, more than 96 people, route validation, travel, or offline mode suppresses the count. The snapshot is refreshed on demand. No wardrobe, speech, peer name, ID, proof, personal message, visits, dynamic label or raw coordinates enter output.
- More than 128 footprints suppresses the landmark section. A future tenfold increase should select the nearest few fixtures per kind from a spatial index maintained by the host, then call this projector with only the local subset. Apply permissions before counting in each local cell and deduplicate across boundaries. The transport and graph history can scale separately from display memory.
- The summary covers hotel surroundings. Individual games still require their own accessibility support. A constrained device still needs its own trusted session transport and a compatible JavaScript runtime or a native port. No network endpoint, remote control, cache, transcript or independent server session is introduced.

## Implementation contract (`room-text.mjs`)

- **Fixed vocabulary & exported helpers**: `rooms` allows exactly 8 names (`Reception`, `Bar`, `Atrium`, `Arcade`, `Hall`, `Backroom`, `Den`, `Warehouse`), exposed via `knownRooms()` (shallow copy) and `isKnownRoom(name)`. `compassDirection(dx, dy)` exposes the 8-way compass classifier (returning `'Here'` on non-finite coordinates). `names` maps 28 landmark kinds (`desk`, `bar`, `shop`, `jukebox`, `music`, `pool`, `chess`, `crt`, `fridge`, `sink`, `cards`, `chair`, `table`, `cabinet`, `gate`, `button`, `locked`, `net`, `fire`, `window`, `plant`, `wall`, `shelf`, `crate`, `lamp`, `terminal`, `tube`, `iris`, with `chair` remapped to `chess`/`crt` when `activity` matches and `wall` excluded from `active` X prompts).
- **Validation & geometry bounds**: `small(s)` requires `1..32` chars; `validID(s)` requires `<= 96` chars matching `/^[A-Za-z0-9_-]+$/`; `point(p)` requires finite `x, y` with `|x|, |y| < 2**43`; `dimension(n)` requires `0 < n <= 8192`; `privateRow(p)` suppresses `hidden || private || blocked || muted || visible === false`. Landmarks require `d <= 220*220`, X-action reach requires strict `d < 86*86`, 8-way compass uses slope threshold `2.414214`, and invalid `maxBytes` (`!Number.isSafeInteger(maxBytes) || maxBytes < 0`) throws `RangeError('Invalid byte budget')`.
- **Output lines & panel**: `projectRoom` emits `'Location unavailable.'` on invalid room/player, `'<Room>. <Checking route|Online|Offline>.'`, `'In transit.'` when `riding`, `'X to stand.'` when `seated`, `'Press X. <label>. <where>.'` for an active landmark, `'One guest nearby.'` / `'<N> guests nearby.'` for opted-in visible peers within `220` px, and up to 6 `'<where>. <label>.'` lines. `openRoomText(api, getFrame)` checks `api.safety?.hidden(id) === false && api.local('mute.' + id, false) === false`.
- **Test coverage**: From `pkgs/id-explorer`, `node --test super/room-text.test.mjs` runs 6 named tests (5 `Text projection` cases and 1 `Text panel` case).
