# Midway Club

[Plan](../../.opencode/plans/midway-club.md)

[Browse the gallery](https://id-launchpad.developing-today.workers.dev/try/player/?app=midway) or [download the offline collection](https://id-launchpad.developing-today.workers.dev/try/midway.download). In a game, choose **Games** to open the gallery. It pauses the clock while you browse. **Back to game** keeps your place. Save before switching games. Use the selector for quick changes. The **Two players** filter shows both simultaneous play and games where you take turns on one device.

## New games

The rules links include controls and example playthroughs. The table games adapt familiar mechanics to short rounds. Casino chips have no cash value. There are no deposits, purchases or external services.

| Play                                                                                                     | Rules                                                           | Players      |
| -------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- | ------------ |
| [Morris Mill](https://id-launchpad.developing-today.workers.dev/try/player/?app=morris-mill)             | [Three men's morris](../../pkgs/id/apps/morris-mill/README.md)  | Hotseat      |
| [Pebble Sow](https://id-launchpad.developing-today.workers.dev/try/player/?app=pebble-sow)               | [Sowing & capture](../../pkgs/id/apps/pebble-sow/README.md)     | Hotseat      |
| [Lantern Boxes](https://id-launchpad.developing-today.workers.dev/try/player/?app=lantern-boxes)         | [Dots and boxes](../../pkgs/id/apps/lantern-boxes/README.md)    | Hotseat      |
| [Crown Crossing](https://id-launchpad.developing-today.workers.dev/try/player/?app=crown-crossing)       | [Pawn race](../../pkgs/id/apps/crown-crossing/README.md)        | Hotseat      |
| [Orchard Eights](https://id-launchpad.developing-today.workers.dev/try/player/?app=orchard-eights)       | [Crazy eights](../../pkgs/id/apps/orchard-eights/README.md)     | Solo         |
| [Pyramid Sun](https://id-launchpad.developing-today.workers.dev/try/player/?app=pyramid-sun)             | [Pyramid solitaire](../../pkgs/id/apps/pyramid-sun/README.md)   | Solo         |
| [Pairs Parlor](https://id-launchpad.developing-today.workers.dev/try/player/?app=pairs-parlor)           | [Memory pairs](../../pkgs/id/apps/pairs-parlor/README.md)       | Hotseat      |
| [Crest Tricks](https://id-launchpad.developing-today.workers.dev/try/player/?app=crest-tricks)           | [Trick-taking](../../pkgs/id/apps/crest-tricks/README.md)       | Solo         |
| [Shutter Nine](https://id-launchpad.developing-today.workers.dev/try/player/?app=shutter-nine)           | [Shut the box](../../pkgs/id/apps/shutter-nine/README.md)       | Solo         |
| [Pig Picnic](https://id-launchpad.developing-today.workers.dev/try/player/?app=pig-picnic)               | [Pig](../../pkgs/id/apps/pig-picnic/README.md)                  | Hotseat      |
| [Summit Dice](https://id-launchpad.developing-today.workers.dev/try/player/?app=summit-dice)             | [Route climbing](../../pkgs/id/apps/summit-dice/README.md)      | Solo         |
| [Fleet Five](https://id-launchpad.developing-today.workers.dev/try/player/?app=fleet-five)               | [Ship, captain & crew](../../pkgs/id/apps/fleet-five/README.md) | Solo         |
| [Velvet Twenty-One](https://id-launchpad.developing-today.workers.dev/try/player/?app=velvet-twenty-one) | [Blackjack](../../pkgs/id/apps/velvet-twenty-one/README.md)     | Solo         |
| [Moon Wheel](https://id-launchpad.developing-today.workers.dev/try/player/?app=moon-wheel)               | [Roulette](../../pkgs/id/apps/moon-wheel/README.md)             | Solo         |
| [Twin Banco](https://id-launchpad.developing-today.workers.dev/try/player/?app=twin-banco)               | [Baccarat](../../pkgs/id/apps/twin-banco/README.md)             | Solo         |
| [Gilded Draw](https://id-launchpad.developing-today.workers.dev/try/player/?app=gilded-draw)             | [Draw poker](../../pkgs/id/apps/gilded-draw/README.md)          | Solo         |
| [Honey Run](https://id-launchpad.developing-today.workers.dev/try/player/?app=honey-run)                 | [Pollen chase](../../pkgs/id/apps/honey-run/README.md)          | Solo         |
| [Pinwheel Pier](https://id-launchpad.developing-today.workers.dev/try/player/?app=pinwheel-pier)         | [Twin-ball pinball](../../pkgs/id/apps/pinwheel-pier/README.md) | Solo         |
| [Rain Diver](https://id-launchpad.developing-today.workers.dev/try/player/?app=rain-diver)               | [Vertical dive](../../pkgs/id/apps/rain-diver/README.md)        | Solo         |
| [Paper Comet](https://id-launchpad.developing-today.workers.dev/try/player/?app=paper-comet)             | [Thermal gliding](../../pkgs/id/apps/paper-comet/README.md)     | Solo         |
| [Crank Castle](https://id-launchpad.developing-today.workers.dev/try/player/?app=crank-castle)           | [Co-op platformer](../../pkgs/id/apps/crank-castle/README.md)   | Simultaneous |
| [Glimmer Otter](https://id-launchpad.developing-today.workers.dev/try/player/?app=glimmer-otter)         | [River exploration](../../pkgs/id/apps/glimmer-otter/README.md) | Solo         |

## Replaying a deal

In the web player, expand **Replay or share this deal** on any new card, dice or casino game. The link carries a game ID and starting seed. Moves, checkpoints and peer settings stay local. Run the same game version to reproduce the same sequence. A different choice can change which draw is consumed next. The seed makes outcomes predictable, so use the games for casual play.

## Platform notes

The launcher presents a single grouped library. Keep exact text on every platform. In the browser, let the guest's visible board drive a canvas renderer. The drawing code owns no simulation state. Clocked games accept manual beats and stay idle before the first order. Controls, clock requirements, input samples and seat modes are per game.

Every complete reference playthrough has to agree across compiled WebAssembly, Plaza and stdio. Exercise the controls at 360 px, check the graphics/text switch and run offline. Use Fleet for actual builds and tests.

## Adding a title

1. Add a package and the three target adapters under `pkgs/id/apps`. Declare only the capabilities the game consumes.
2. Add the game, controls, mode and family to the shared `midway` map. Include the game in the store category. Regenerate the app roster and packaged catalog.
3. Draw the visible play area from the Roc view. The renderer returns the first and last text rows it illustrates. Keep hidden information out of both the text and scene. The release snapshots each seed-zero view once for the gallery. Browsing uses no live game instances.
4. Add a full command tape, expected fields and a first-touch action. Run `pkgs/id/scripts/verify-midway.sh` and `pkgs/id-explorer/test/midway-browser.sh` on Fleet with the starter tools. Confirm the playthrough, reset, snapshot round trip, mobile layout and offline page.
