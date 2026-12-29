# Super • Setting out a festival

## Acceptance plan

- [ ] Approach each south bar booth. Open its table, or choose the booth button from the card deck. Choose upholstery, a surface, a centerpiece and a rug. Save the look on this device. Verify that an adjacent booth and a second device stay unchanged.
- [ ] At each of the three hall tables, preview layouts with different dance squares, processional carpets or constellation inlays. Select the accent and table defaults. Share the hall design. Verify peer updates and a fresh connection after a restart.
- [ ] Confirm a personal design takes priority until Show shared is selected. Close an unfinished preview, try a stale edit, restore the house look, and disconnect before submitting. Check that the editor never queues a silent shared change.
- [ ] Keep all drawings beneath the actors or inside existing table and chair silhouettes. Keep dimensions, booth seating, floor routes, football bounces and rail travel unchanged. No event animation is required.
- [ ] Reject unrecognized keys, arbitrary values and distant edits at the server. Verify official and offline clients use identical collision maps and that the service worker retains the editor on its next shell update.

## Player controls

Use **Dress booth** from any south card table, or interact with a plain table in the south bar or festival hall. Choose the seats, table linen, centerpiece and rug. Changes appear both on the floor and in a miniature of the current table. Close the editor to discard an unfinished preview. **Keep on device** sets a private override, **Show shared** clears it, and **Share with room** submits the design for everyone. To undo a shared design choose **Preview house** and then share.

From a hall table choose **Festival hall**. A dance square fills the central open area, a lantern promenade runs north to south, and the observatory places star charts around a circular inlay. Choose an accent and a centerpiece for the three hall tables. Individually dressed tables take precedence. Set a table to all House values to reconnect it to the festival. A client's wardrobe palette translates the shared choices into colors, so two skins can show different hues for the same design. All event graphics are static.

## Server and client contract

| Fixture                   | Allowed choices                                                        | Where to edit                                         |
| ------------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------- |
| `booth0` through `booth2` | Four indices from 0 to 4, ordered as seats, linen, centerpiece and rug | Three south card tables, west to east                 |
| `booth3` through `booth5` | Same four indices                                                      | Three south plain tables, west to east                |
| `booth6` through `booth8` | Same four indices                                                      | Hall northwest, northeast and southeast table islands |
| `festival`                | Three indices from 0 to 3, ordered as plan, accent and centerpiece     | Any of the three hall tables                          |

The server checks the exact key and shape, the current revision, proximity to the correct fixture, wall occlusion and transit status. Acknowledged changes reuse the existing SQLite fixture transaction and public event stream. Local preferences use the profile's `events.v1` key. Personal overrides are not removed until a matching server response arrives while the editor is open. A lost acknowledgement can leave a shared edit committed while the personal override is still visible. Use **Show shared** to check.

## Evidence and limits

Twelve named tests in `events.test.mjs` cover every legal index tuple, table reach, spatial invariance, a ball bounce, cache fallback, stale edits, persistence through server reconstruction, preview and acknowledgement, canvas transforms, symmetric profile isolation (`ORA-EVENTS-ISOLATION`, `#27757`), strict editor validation and offline/optimistic locking (`ORA-EVENTS-EDITOR`, `ORA-EVENTS-SYNC-OPTIMISTIC`), shared 52-card conservation (`oracle: cards.mjs`), and immutable pointer-DAG theme undo (`oracle: theme-dag.mjs`), alongside three edge tests in `events-edge.test.mjs` covering defensive-copy decor metadata helpers, `normalizeDecor` wire-vector validation/fallback, and null/missing-object guards on `serves`, `boothTone`, and `setting`. Run them with the floor, world, release and cross-app cache checks. Review the physical phone layout, keyboard focus and concurrent users separately. The release ledger records results.

Track #27668 for larger events. The nine islands stay anchored so a floor change cannot trap an avatar, invalidate stored movement or interfere with a ball in flight. The design supports 64 hall tuples and 625 tuples per table, with some equivalent results when options are unused. A tenfold increase in islands would need a stable address registry, a per-viewport decor lookup and expanded catalog bounds. Actual furniture relocation would also require an occupancy check, authoritative map versions, server and client collision parity, a compatible replay model and a rollback path for offline positions. `events.mjs` exports `isDecor`, `validDecor`, `isHallBooth`, `decorOptionCount`, `defaultDecor`, `normalizeDecor`, `serves`, `themeHistory(api, key)`, `barThemeDag(api, key)`, `renderCardTable` (re-exported from `./cards.mjs`), `design`, `keep`, `boothTone`, `setting`, `hallFloor`, and `decorate`; local change history for restoring earlier booth/hall designs is backed by `theme-dag.mjs` (immutable pointer-DAG undo without payload duplication, cycle guard, and direct jump). Event schedules and moderation roles remain open.
