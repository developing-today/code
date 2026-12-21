# Super • north-up floor contract

The five drawings fix the order of spaces, sight lines and discoveries. Coordinates are logical pixels with Y increasing south. At the transport threshold (0,220), walk south to the service door, west into the arcade and south into the indoor garden. No route hints in-world. A 22 px body can pass through the hall on either side of a second person. Decorative surfaces never need a network fetch. This module owns placement, collision footprints and drawing. The host owns motion, shared state, controls and activation.

## Acceptance ledger

| Area         | Oracle                                                                                                                                                                                                  | Status                        |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| Entry        | Spawn at reception within sight of counter. Desk, booths and two ways into open hall. Fixed north and camera limits per enclosed room.                                                                  | Implemented · awaiting checks |
| South bar    | Reach seats, service, shop, jukebox and cards past open eastern end of divider. Southern windows and lounge furniture.                                                                                  | Implemented · awaiting checks |
| Plant hall   | Cross beneath arcade via foliage and instrument. No blocking wall on way north.                                                                                                                         | Implemented · awaiting checks |
| Arcade       | Two six-machine banks in front, three four-machine banks behind. Two-person lateral clearance and three-person central aisle. 24 assigned catalog slots and shutter.                                    | Implemented · awaiting checks |
| Service room | Unmarked east doorway. Clear line north. Opposite pool, beyond it CRT on folding table. Chess and paired seats south, then L counter, sink and powered fridge. Clear southeast approach.                | Implemented · awaiting checks |
| Hall         | Two east-west pitches and four goals. Far pitch enclosed, three gates plus rail control. Additional smaller enclosed pitch by arcade seats. Three skylight pools, fireplaces, open event space.         | Implemented · awaiting checks |
| Den          | Day and night treatment, drinks/lounge seating, shutter and inaccessible interior. No NPCs.                                                                                                             | Implemented · awaiting checks |
| Topology     | Flood-fill body-sized clearance from spawn to every activity, cabinet and warehouse in default configuration. Locked room excluded. Dynamic gates and shutter have consistent draw and collision state. | Implemented · awaiting checks |

Bodies, balls, audio, replay, occupancy interlocks, day cycle, cabinet renderer, map, floor changes and interaction panels are integration checks. The catalog is supplied in intended display order by the host. No random reassignment mid-visit. Measure frame time on target hardware before claiming headroom. High-density decorations should be culled by viewport before rasterization.

### Verification and remaining limits

`floor.test.mjs` uses three independent oracles. First check ordered room landmarks, sight lines and cabinet spacing. Then flip each gate against the grouped override. Last flood-fill the walkable plane with obstacles expanded by one body radius and check interaction approaches and exclusions. Passing requires all three, followed by a browser walk to check the camera, interaction priority and presentation. I left a path through foliage at x = −710 so the first impression offers a direct route to the arcade without advertising the next room.

- #27658 covers camera, navigation and low-end rendering. The drawing supplies a cutaway and bounding boxes. Smooth camera interpolation and wall occlusion need host verification in portrait and landscape. Visual scale is interpretive. The thin wall has an unmarked gap.
- #27661 covers interaction fidelity. The room reads settled ball and piece coordinates from shared state. Intermediate movement appears inside panels. Inline CRT and chess seats use the activity field on chair objects.
- #27662 covers ambience, field gates and timing. The 2D floor has a fixed north orientation and three marked pitches. Motion, sound, lighting and safe closure depend on integration with atmosphere and the server.
- #27663 and #27668 cover curation, occupancy and reskins. The first 24 entries repeat cyclically on a short catalog. A palette supplies central hues. Tile colors, text, layout and object dimensions still need a general asset manifest. Gates do not independently authorize room changes.
- Rendering scales floor tile work to the visible rectangle. The object scan is linear in fixed furniture count. For a tenfold increase, index occupancy by 256 px cells, cache static tile chunks by theme and benchmark draw time at the target pixel ratio. Repeat using reduced draw detail before increasing the active viewport on constrained devices.
