# Super • Patch counter

## Acceptance plan

- [ ] New guests see the original hotel. Preview a festival, apply it explicitly, reopen and restore the house look. Verify furniture tones, cabinet glow, labels, beverages, jingles and music arrangements. Collision, identity and world state should be unchanged.
- [ ] Visit each room twice and compare stamps. A stamp is granted once per local profile. Unvisited secret rooms stay unnamed. Collect independent paths to unlock distinct garment patterns.
- [ ] Try a locked recipe. Complete the required circuit, stitch a patch, wear it, change the jacket and recover a sewn design from a prior festival. Check that stamp and recipe costs never involve money, an external trade, or a shared inventory mutation.
- [ ] Test touch and keyboard controls, focus after changes, text names for colors, high contrast and restoration after reload. Try offline state and malformed cached values. Do not issue official badges for local progress.

## Implementation

At the counter, seven standard jacket colors are always available. House lights is the default. Winter glass and Lantern parade replace selected furniture colors, cabinet lighting, fixture names, room arrangements of music, sound cues and beverage labels when chosen. The house garden melody remains editable. Reverting a look does not remove a jacket. Skin selection reloads the view through the host callback. The view is personal and the rest of the room remains shared.

| Pattern       | Required stamps     | Pin       |
| ------------- | ------------------- | --------- |
| First round   | Reception, Bar      | Bell      |
| Garden club   | Atrium, Den, Bar    | Leaf      |
| High score    | Arcade, Hall, Den   | Lightning |
| After hours   | Backroom, Warehouse | Crescent  |
| House regular | All eight spaces    | Star      |

A recipe can be sewn once per theme. Each design has one distinct six-digit jacket color. The renderer maps that color to the same stitched icon on each client. Anyone can choose the same color outside this UI. It grants no authority, ownership, official title or trade value. Color updates use the regular pose channel. Stamps and completed recipes use the existing per-profile local cache. No spending or payment surface exists.

## Evidence and open checks

The three named tests in `wardrobe.test.mjs` exercise all 256 room subsets, fifteen jacket and stitch combinations, arrangement lengths, pack switching and cache failure. The parent ledger tracks Fleet runs. Manual keyboard, small-screen, screen-reader, offline reload and multi-client appearance checks remain to be recorded. Track #27668 for online event scheduling, sharing across devices, richer materials, server-awarded achievements and trusted exchanges. Stamps are local progress and not evidence of play to a remote observer.
