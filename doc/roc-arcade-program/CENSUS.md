# ROC Inventory Automated Census

- **Roc compiler:** `Roc compiler version nightly-2026-10-04-130536d`
- **Apps scanned:** 393 (386 passing, 7 failing)
- **Packages scanned:** 78 (77 passing, 1 failing)
- **Legacy `pkgs/roc/applications/` entrypoints:** 8
- **Missing `web/main.roc`:** none
- **Missing `program/main.roc`:** none
- **Missing `stdio/main.roc` (0):** none
- **Thin apps `<250 LOC` (0):** none

## Failing Apps

| App                 | Failures                                      | Detail                                                                                                                                                                                                                     |
| ------------------- | --------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `case-slug-convert` | `test`                                        | test: quit.game_debt == 45 and restore(snapshot(quit)) == quit and replay.game_debt == 45 and paid.game_score == 55 and paid.game_debt == 0 and reset.game_debt == 15 and reset.game_variant == 1 and re                   |
| `coral-casino`      | `test`                                        | test: } Mentioned values: live_hand = { ..init(1), live: Bool.True, hands: [[1, 2], [3, 4], [5, 6], [7, 8]], dealer: [9, 10], deck: [11, 12, 14], path: "x", } Ran 121 tests in 1145.5 ms.: 120 passed 1 f                 |
| `jwt-inspect`       | `test`                                        | test: ── ✗ fail ────────────────────────────────────────────────── core/App.roc:1583:1 expect { failed = update(fixture({}), 1, "decode abc") restore(snapshot(failed)) == failed } Ran 553 tests in 3681.1 ms.:           |
| `kuromasu`          | `test`                                        | test: TIMEOUT after 120s                                                                                                                                                                                                   |
| `pacifism`          | `check:program, check:web, check:stdio, test` | check:program: ── ✗ file not found ──────────────────────────────────────────────────────────── /home/antigravity/developing-today/wt-r8-m3/pkgs/id/packages/id-sprites/Gallery. roc: FileNotFound. ── 1 error and 0 warni |
| `sprite-studio`     | `check:program, check:web, check:stdio, test` | check:program: ── ✗ file not found ──────────────────────────────────────────────────────────── /home/antigravity/developing-today/wt-r8-m3/pkgs/id/packages/id-sprites/Gallery. roc: FileNotFound. ── 1 error and 0 warni |
| `sudoku`            | `test`                                        | test: TIMEOUT after 120s                                                                                                                                                                                                   |

## Failing Packages

| Package      | Mode                | Detail                                                                                                                                                                               |
| ------------ | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `id-sprites` | `tests/package.roc` | ── ✗ file not found ──────────────────────────────────────────────────────────── /home/antigravity/developing-today/wt-r8-m3/pkgs/id/packages/id-sprites/Gallery. roc: FileNotFound. |

## All Apps

| App                        | Type  | Surface  |  LOC | Score | Prog | Web  | Stdio | Test | Graph | Failures                                    |
| -------------------------- | ----- | -------- | ---: | ----: | :--: | :--: | :---: | :--: | :---: | ------------------------------------------- |
| `abyss-ledger`             | game  | text     | 2617 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `akari-lightup`            | game  | text     | 1296 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `anagram-arena`            | game  | text     | 1014 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `ant-colony-sim`           | game  | text     | 1068 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `apex-chrono`              | game  | text     |  630 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `aquarium-stocking`        | core  | semantic | 1796 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `arc-sling`                | game  | text     | 2971 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `archivists-conspiracy`    | game  | text     | 2491 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `artillery-wind`           | game  | text     |  554 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `asteroids`                | game  | screen   | 1976 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `atc-sequencing`           | game  | text     |  940 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `atlas-notes`              | other | —        |    0 |    20 |  —   |  —   |   —   |  —   |   —   | —                                           |
| `aurora-reach`             | core  | semantic | 1626 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `awg-wire-drop`            | core  | semantic | 1156 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `axiom-blocks`             | game  | text     | 1823 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `backgammon`               | game  | text     | 1548 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `basalt-borough`           | game  | text     | 1687 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `base-encoding-inspect`    | core  | semantic | 1508 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bastion-turn`             | game  | text     | 3481 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `battery-pack-calc`        | core  | semantic | 1279 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `battleship`               | core  | semantic | 1956 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `beat-cascade`             | game  | text     |  694 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bellhop-peak`             | game  | text     |  686 |    77 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `berzerk-rooms`            | game  | text     |  609 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bill-split`               | core  | semantic | 1410 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `binairo`                  | game  | text     |  640 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bloodline-ascent`         | game  | text     | 3327 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `body-metrics-calc`        | core  | semantic | 1187 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `boids-flock`              | game  | text     | 1767 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bomber-arena`             | game  | text     | 1041 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bookmarks`                | core  | semantic | 1579 |    90 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `brass-darts`              | game  | text     |  794 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `brass-lantern-if`         | game  | text     | 2826 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bricks`                   | game  | text     | 1125 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bridge`                   | core  | text     | 1337 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bridge-builder`           | game  | text     | 1041 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `btu-sizing`               | core  | semantic |  360 |    69 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bubble-keep`              | game  | screen   | 3005 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `bulls-and-cows`           | game  | text     | 1435 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `burrow`                   | game  | screen   | 2254 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `burrow-bell`              | game  | text     |  672 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cage-sudoku`              | game  | text     | 2122 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cairn`                    | game  | text     | 1548 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cal-personal`             | core  | semantic | 3840 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cal-shared`               | core  | semantic | 2195 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `calc-basic`               | core  | semantic | 1156 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `calc-graph`               | core  | semantic | 1592 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `calc-prog`                | core  | semantic | 1299 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `calc-sci-rpn`             | core  | semantic | 1817 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `calc-units-fx`            | core  | semantic | 2577 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `canasta`                  | game  | text     |  955 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `canopy-courier`           | game  | text     |  612 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `capacitor-code`           | core  | semantic |  878 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cart-runner`              | game  | text     |  860 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `case-slug-convert`        | core  | semantic | 2551 |    75 |  OK  |  OK  |  OK   | FAIL |   —   | test                                        |
| `cave-copter`              | game  | text     |  925 |    87 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `cells`                    | game  | screen   | 1787 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `centipede-trail`          | game  | text     | 1574 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `chain-blobs`              | game  | text     | 2719 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `checkers`                 | game  | screen   | 2459 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `checklist`                | core  | semantic | 2115 |    90 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `chess`                    | game  | screen   | 2496 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `chip8`                    | game  | screen   | 2989 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `chmod-bitmask`            | core  | semantic | 1430 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `chomper-maze`             | game  | text     | 1886 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `chord-scale-finder`       | core  | semantic | 1318 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cistern-keep`             | game  | text     | 1094 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `citadel-duel`             | game  | text     |  803 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `citadel-race`             | game  | text     | 1007 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cloud-cobbler`            | game  | screen   | 1177 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `codenames`                | core  | text     | 1265 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `coffee-brew-ratio`        | core  | semantic |  373 |    69 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `colony`                   | game  | screen   | 2190 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `color-contrast-palette`   | core  | semantic | 1340 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `combo-forge`              | game  | text     |  706 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `comet-rally`              | game  | text     |  931 |    87 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `compass-flip`             | game  | text     |  680 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `compost-ratio`            | core  | semantic |  839 |    77 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `compound-growth`          | core  | semantic |  941 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `concrete-gravel-calc`     | core  | semantic | 1234 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `connect-four`             | game  | text     | 2056 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `contacts`                 | core  | semantic | 1310 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `copper-current`           | game  | screen   |  831 |    87 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `coral-casino`             | game  | text     |  683 |    67 |  OK  |  OK  |  OK   | FAIL |   —   | test                                        |
| `core-arena`               | game  | text     | 2379 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `core-graph`               | core  | semantic | 1686 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `crank-castle`             | game  | text     | 1718 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `craps`                    | game  | text     |  506 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `crest-tricks`             | game  | text     |  764 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cribbage`                 | core  | semantic | 1649 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cron-explain`             | core  | semantic | 2018 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `crown-crossing`           | game  | text     |  943 |    77 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cryptogram`               | game  | text     |  781 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `cube-drills`              | game  | text     |  931 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `daily-lexicon`            | game  | text     | 2489 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `data-schema-format`       | core  | semantic | 2811 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `date-business-days`       | core  | semantic | 1248 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `deck-delver`              | game  | text     | 2625 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `decks`                    | core  | semantic | 1603 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `default-view`             | core  | semantic | 1549 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `defender-scroll`          | game  | text     | 1738 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `delta-works`              | game  | text     |  838 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `dice-notation-lab`        | core  | semantic | 1282 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `diff-patch-view`          | core  | semantic | 2038 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `diplomacy-at-dawn`        | game  | text     | 2968 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `dipole-antenna`           | core  | semantic | 1551 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `dockyard-dash`            | game  | text     |  882 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `docs-viewer`              | core  | semantic | 1683 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `domino-docks`             | game  | text     |  837 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `domino-topple`            | game  | text     |  820 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `dragon-inn-door`          | game  | text     | 3279 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `drift-salvage`            | game  | text     |  556 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `drive-time`               | core  | semantic | 1446 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `echo-bats`                | game  | text     |  503 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `echo-spire`               | game  | text     | 2432 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `eight-queens`             | game  | text     |  479 |    69 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `eights`                   | game  | text     | 1387 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `elevator-dispatch`        | game  | text     |  948 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `ember-engine-idle`        | game  | text     | 2513 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `ember-quest`              | game  | screen   | 2581 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `emberhold`                | game  | text     |  919 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `env-config-audit`         | core  | semantic | 2258 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `epidemic-grid`            | game  | text     |  645 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `epoch-time-convert`       | core  | semantic | 1124 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `euchre-table`             | game  | text     | 1160 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `ev-charging-planner`      | core  | semantic | 2318 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `falling-sand-lab`         | game  | text     | 1512 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `farkle`                   | game  | text     |  955 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `faultline`                | game  | text     | 1256 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `fence-post-calc`          | core  | semantic | 1687 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `fifteen-puzzle`           | core  | semantic | 1063 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `file-drop-share`          | core  | semantic | 2555 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `file-explorer`            | core  | semantic | 1767 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `fillomino`                | game  | text     |  880 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `fish-tank-sim`            | game  | text     |  660 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `fleet-five`               | game  | text     | 2002 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `floor-pack`               | core  | semantic | 1782 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `focus-blocks`             | core  | semantic |  947 |    77 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `frame-mitre-calc`         | core  | semantic | 1554 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `freecell`                 | core  | semantic | 1576 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `futoshiki`                | core  | semantic | 1353 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `galley-rush`              | game  | text     |  944 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `gauntlet-crawl`           | game  | text     | 1516 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `gear-pulley-ratio`        | core  | semantic | 1344 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `gemini-viewer`            | core  | semantic | 2626 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `ghost-armada`             | game  | text     | 2619 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `gilded-draw`              | game  | text     |  716 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `gin-rummy`                | core  | semantic | 1674 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `girder-climb`             | game  | text     | 3198 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `glass-orchard`            | game  | text     | 1043 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `glimmer-otter`            | game  | text     | 1761 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `go`                       | game  | text     |  917 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `gopher-viewer`            | core  | semantic | 2445 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `grade-gpa-calc`           | core  | semantic | 1374 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `graph-explorer`           | core  | semantic | 3031 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `gravity-flip`             | game  | text     | 1586 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `gravity-slalom`           | game  | text     | 1421 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `guildhall-frontier`       | game  | text     | 3578 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `hanabi`                   | core  | semantic | 1370 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `harbor-auction`           | game  | text     |  715 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `harbor-hex`               | game  | text     | 1737 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `hash-checksum`            | core  | semantic | 1871 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `hashi-bridges`            | game  | text     | 1209 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `hearts`                   | core  | semantic | 1762 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `heirloom-bazaar`          | game  | text     | 2805 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `hex-minesweeper`          | game  | text     |  971 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `hex-pulse`                | game  | text     | 1653 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `hex-tactics`              | game  | text     | 1680 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `hitori`                   | game  | text     | 1057 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `hnefatafl`                | game  | screen   | 1614 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `holdem`                   | core  | semantic | 1480 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `honey-run`                | game  | text     |  951 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `horde-survival`           | game  | text     |  849 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `horde-vanguard`           | game  | text     | 3088 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `html-viewer`              | core  | semantic | 2845 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `http-request-craft`       | core  | semantic | 2347 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `http-status-ref`          | core  | semantic | 1170 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `hyperfold-maze`           | game  | text     |  748 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `ice-crown`                | game  | text     |  925 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `image-viewer`             | core  | semantic | 1901 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `instagram`                | core  | semantic | 1554 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `irc`                      | core  | semantic | 1081 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `jira`                     | core  | semantic | 1449 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `joust-flap`               | game  | text     | 1004 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `jwt-inspect`              | core  | semantic | 1961 |    75 |  OK  |  OK  |  OK   | FAIL |   —   | test                                        |
| `kakuro`                   | core  | semantic | 1152 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `kenken`                   | game  | text     |  904 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `killer-sudoku`            | game  | text     | 1595 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `knight-tour`              | game  | text     |  733 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `koi-koi`                  | core  | semantic | 1339 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `kuromasu`                 | game  | text     |  980 |    67 |  OK  |  OK  |  OK   | FAIL |   —   | test                                        |
| `lantern-boxes`            | game  | text     | 1907 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lantern-karts`            | game  | text     | 1829 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lantern-lanes`            | game  | text     |  771 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lantern-logic`            | game  | text     |  793 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `launchpad`                | core  | semantic | 1605 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `laundry-symbols`          | core  | semantic | 1319 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `layout`                   | core  | semantic | 1552 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lemming-rescue`           | game  | text     | 1072 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lending`                  | core  | semantic | 1434 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `letter-lattice`           | game  | text     | 1303 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lexicon-ledger`           | game  | text     | 2474 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `liars-dice`               | core  | semantic | 1255 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `light-trails`             | game  | text     | 1373 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lights-out`               | game  | text     |  767 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `loan-debt-amortizer`      | core  | semantic | 1685 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `log-trace-slicer`         | core  | semantic | 2322 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `loom-loop`                | game  | text     |  914 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `loomdeep`                 | game  | text     | 2232 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lora-link-budget`         | core  | semantic | 1174 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lounge`                   | core  | text     | 2252 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lumber-boardfoot`         | core  | semantic | 1182 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `lunar-lander`             | game  | text     |  796 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `mahjong-solitaire`        | game  | text     | 1255 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `mancala`                  | game  | text     | 1222 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `marble-roll`              | game  | text     |  712 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `markdown-table-pivot`     | core  | semantic | 1375 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `mastermind`               | core  | semantic | 1001 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `masyu`                    | core  | semantic | 1141 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `maze-race`                | game  | text     |  837 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `media-viewer`             | core  | semantic | 2655 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `meeting-planner`          | other | —        |    0 |    20 |  —   |  —   |   —   |  —   |   —   | —                                           |
| `metronome-tap-tempo`      | core  | semantic | 1223 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `mexican-train`            | core  | semantic | 1960 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `mind-map`                 | core  | semantic | 1847 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `minesweeper`              | game  | text     |  661 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `mini-crossword`           | game  | semantic | 1669 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `mirror-lasers`            | game  | text     |  765 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `mirror-market`            | game  | text     |  805 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `mirror-vault`             | game  | text     | 2012 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `missile-command`          | game  | text     |  977 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `moon-wheel`               | game  | text     |  506 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `morris-mill`              | game  | text     | 1215 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `mortgage-refinance`       | core  | semantic | 1455 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `moving-load-estimator`    | core  | semantic | 1444 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `night-ferryman`           | game  | text     |  547 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `nonogram-picross`         | game  | text     | 1463 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `notebook`                 | core  | semantic | 2630 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `notion`                   | core  | semantic | 1128 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `nurikabe`                 | game  | text     | 1264 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `obsidian`                 | core  | semantic | 1891 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `oh-hell`                  | core  | semantic | 1700 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `ohms-led-divider`         | core  | semantic | 1940 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `orb-merge`                | game  | text     | 2399 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `orbit`                    | game  | screen   | 1732 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `orbit-arcade`             | game  | text     |  798 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `orbit-sweep`              | game  | text     |  738 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `orchard-eights`           | game  | text     |  705 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pacifism`                 | game  | screen   | 1184 |    40 | FAIL | FAIL | FAIL  | FAIL |   —   | check:program, check:web, check:stdio, test |
| `paddle-ball`              | game  | text     |  862 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `paint-plan`               | core  | semantic | 1386 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pair-paths`               | game  | text     | 1618 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pairs-parlor`             | game  | text     |  765 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `paper-comet`              | game  | text     | 1586 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `paper-size-ref`           | core  | semantic | 1362 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `particle-playground`      | game  | text     |  990 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `password-entropy`         | core  | semantic | 1832 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pastebin`                 | core  | semantic | 1241 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pastebin-snippet`         | core  | semantic | 1160 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `patience`                 | game  | text     |  835 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `paycheck-estimator`       | core  | semantic | 1242 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pebble-sow`               | game  | text     |  700 |    77 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `peg-solitaire`            | game  | text     | 1145 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pentomino-tiling`         | core  | semantic | 1009 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pet-feeding-calc`         | core  | semantic | 2023 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `phpbb`                    | core  | semantic | 1903 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pig-picnic`               | game  | text     | 1392 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pinball-table`            | game  | text     | 1358 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pinochle`                 | core  | semantic | 1067 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pinwheel-pier`            | game  | text     |  482 |    74 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pipe-puzzle`              | game  | text     |  930 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `poker-dice`               | game  | text     |  962 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `poll`                     | core  | semantic | 1464 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pool-chemistry`           | core  | semantic | 1823 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `power-cost`               | core  | semantic | 1637 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `print-fit`                | core  | semantic | 1130 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `prism-match`              | game  | text     | 2636 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `prism-quay`               | game  | text     |  756 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pwm-frequency`            | core  | semantic | 1108 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `pyramid-sun`              | game  | text     |  769 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `qotd`                     | core  | semantic | 1884 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `qr`                       | core  | semantic | 2158 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `quarry-four`              | game  | text     |  519 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `quiet-march`              | game  | screen   |  860 |    87 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `race-pace-splits`         | core  | semantic | 1527 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `rain-diver`               | game  | text     | 1797 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `rain-harvest-calc`        | core  | semantic | 1817 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `reading-pace`             | core  | semantic |  882 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `recipe-scaler`            | core  | semantic | 1728 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `recommendations`          | core  | semantic | 1711 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `reef-rush`                | game  | text     |  827 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `regex-glob-test`          | core  | semantic | 2553 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `rent-affordability`       | core  | semantic | 1664 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `resistor-code`            | core  | semantic | 1211 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `reversi`                  | game  | text     |  719 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `rhythm-lanes`             | game  | text     | 1025 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `ribbon-rush`              | game  | text     | 2021 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `riichi-mahjong`           | game  | text     | 3207 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `river-crossing`           | game  | text     |  699 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `rogue-fov-dungeon`        | game  | text     | 2475 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `roof-pitch-calc`          | core  | semantic | 1367 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `rummy-500`                | core  | semantic | 1407 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `rune-caverns`             | game  | text     | 1288 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `sale-price`               | core  | semantic | 1597 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sand-factory`             | game  | text     | 2946 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `savings-goal`             | core  | semantic | 1720 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `screen-dpi-aspect`        | core  | semantic | 1460 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `seed-germination-planner` | core  | semantic | 1316 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `semver-range`             | core  | semantic | 1484 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `serial-baud-timing`       | core  | semantic |  985 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `set-daily`                | core  | semantic | 1028 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sheets`                   | core  | semantic | 3230 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `shift-hours`              | core  | semantic | 1024 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `shikaku`                  | game  | text     |  559 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `shoe-size-convert`        | core  | semantic | 1866 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `shogi`                    | game  | text     | 1412 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `shutter-nine`             | game  | text     | 1850 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `signal-circuit`           | game  | text     | 2290 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `skat`                     | core  | semantic | 2111 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sketch`                   | core  | semantic | 1075 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sky-courier`              | game  | semantic |  734 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `skyscrapers-puzzle`       | game  | text     | 1194 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `slipstream-sleds`         | game  | text     |  948 |    77 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `slitherlink`              | game  | text     | 1250 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `snake-arena`              | game  | text     | 1216 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sokoban`                  | game  | text     | 1312 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `solar-tilt-planner`       | core  | semantic | 1589 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sonar-hunt`               | game  | text     | 2718 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sourdough-hydration`      | core  | semantic | 1513 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `space-invaders`           | game  | screen   | 1272 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `spades`                   | core  | semantic | 1844 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `spider-solitaire`         | core  | semantic | 1313 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sprite-studio`            | core  | screen   | 1192 |    40 | FAIL | FAIL | FAIL  | FAIL |   —   | check:program, check:web, check:stdio, test |
| `ssh-viewer`               | core  | semantic | 2019 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `stair-stringer`           | core  | semantic | 1438 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `star-sector-bbs`          | game  | text     | 2540 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `star-swarm`               | game  | screen   | 4000 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `starfall-barrage`         | game  | text     |  679 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sticky-didit`             | core  | semantic | 1304 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `stitch-row-counter`       | core  | semantic | 1116 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `stix-slice`               | game  | text     | 2871 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `street-brawler`           | game  | text     | 2795 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `study`                    | core  | semantic | 1500 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `stunt-bike-trials`        | game  | text     | 1349 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `subnet-cidr`              | core  | semantic | 1752 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sudoku`                   | game  | text     | 1297 |    75 |  OK  |  OK  |  OK   | FAIL |   —   | test                                        |
| `summit-bluff`             | game  | text     |  690 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `summit-dice`              | game  | text     | 1387 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `sundial-sprint`           | game  | text     |  469 |    74 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `switchback`               | game  | text     |  658 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tangram`                  | game  | text     | 1262 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `telnet-viewer`            | core  | semantic | 2096 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tempest-tunnel`           | game  | text     | 1687 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tents-and-trees`          | game  | text     |  604 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `territory`                | game  | screen   | 2138 |    95 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tetromino-well`           | game  | text     | 2160 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `text-counter`             | core  | semantic | 1247 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tic-tac-toe`              | game  | text     | 1542 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tidal-abbey`              | game  | text     |  437 |    69 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tide-lines`               | game  | text     | 1519 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tide-merge`               | game  | text     |  618 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tile-grout-calc`          | core  | semantic | 1690 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `timers`                   | core  | semantic | 1195 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tower-defense-grid`       | game  | text     | 1169 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `traffic-flow-sim`         | game  | text     | 1004 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `traffic-jam`              | game  | text     | 1091 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `trio-drop`                | game  | text     | 1047 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `trip-cost`                | core  | semantic | 1225 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tunnel-digger`            | game  | text     | 1058 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `twelve-bridges`           | game  | text     |  587 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `twin-banco`               | game  | text     |  402 |    74 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `twinstick-arena`          | game  | text     | 1583 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `twitter`                  | core  | semantic | 1482 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `tyre-size-compare`        | core  | semantic | 1703 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `unit-price`               | core  | semantic | 1235 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `ups-runtime`              | core  | semantic | 1429 |    85 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `url-codec`                | core  | semantic | 2610 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `uuid-ulid-inspect`        | core  | semantic | 1170 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `vault-dice`               | game  | text     |  681 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `vaultbreak`               | game  | text     | 2572 |    95 |  OK  |  OK  |  OK   |  OK  |   Y   | —                                           |
| `vector-tank`              | game  | text     | 1518 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `velvet-twenty-one`        | game  | text     |  708 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `volt-vault`               | game  | text     | 1873 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `wallpaper-rolls`          | core  | semantic | 1449 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `well-plunge`              | game  | text     | 2071 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `whiteboard`               | core  | semantic | 1905 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `wildfire-spread`          | game  | text     |  853 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `window-tax`               | game  | text     |  836 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `wireguard-planner`        | core  | semantic | 1703 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `wireworld-lab`            | game  | text     | 1047 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `word-search`              | game  | text     |  602 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `yacht`                    | game  | text     | 1181 |    90 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |
| `yarn-yardage-scaler`      | core  | semantic |  960 |    82 |  OK  |  OK  |  OK   |  OK  |   —   | —                                           |

## All Packages

| Package                    | Mode                |  LOC | Status |
| -------------------------- | ------------------- | ---: | ------ |
| `id-app-kit`               | `tests/package.roc` | 2428 | OK     |
| `id-archivists-conspiracy` | `tests/package.roc` |  990 | OK     |
| `id-auction-view`          | `tests/package.roc` |  109 | OK     |
| `id-audio-mml`             | `tests/package.roc` | 2567 | OK     |
| `id-axiom-rules`           | `tests/package.roc` |  450 | OK     |
| `id-bastion-turn`          | `tests/package.roc` |  330 | OK     |
| `id-brass-lantern`         | `tests/package.roc` |  733 | OK     |
| `id-brick-breaker`         | `tests/package.roc` |  511 | OK     |
| `id-cage-sudoku`           | `tests/package.roc` |  285 | OK     |
| `id-calculator`            | `tests/package.roc` |  867 | OK     |
| `id-calendar-recurrence`   | `tests/package.roc` | 6196 | OK     |
| `id-cards`                 | `tests/package.roc` |  327 | OK     |
| `id-catchment`             | `tests/package.roc` |  174 | OK     |
| `id-chomper-maze`          | `tests/package.roc` |  320 | OK     |
| `id-circuits`              | `tests/package.roc` |  717 | OK     |
| `id-codec`                 | `tests/package.roc` | 2414 | OK     |
| `id-color`                 | `tests/package.roc` |  912 | OK     |
| `id-currency-quote`        | `tests/package.roc` |  413 | OK     |
| `id-daily-lexicon`         | `tests/package.roc` |  169 | OK     |
| `id-dice-scorecard`        | `tests/package.roc` |  845 | OK     |
| `id-directional-input`     | `tests/package.roc` |  460 | OK     |
| `id-dragon-inn`            | `tests/package.roc` |  273 | OK     |
| `id-economy`               | `tests/package.roc` | 2567 | OK     |
| `id-ember-contracts`       | `tests/package.roc` |   99 | OK     |
| `id-ember-engine`          | `tests/package.roc` |  218 | OK     |
| `id-encoding`              | `tests/package.roc` | 1263 | OK     |
| `id-feed-reader`           | `tests/package.roc` |  623 | OK     |
| `id-finance`               | `tests/package.roc` |  369 | OK     |
| `id-foundation`            | `tests/package.roc` | 4672 | OK     |
| `id-go9`                   | `tests/package.roc` | 2044 | OK     |
| `id-graph`                 | `tests/package.roc` | 1606 | OK     |
| `id-hash`                  | `tests/package.roc` | 1959 | OK     |
| `id-hidden-view`           | `tests/package.roc` |  355 | OK     |
| `id-interaction`           | `tests/package.roc` | 4264 | OK     |
| `id-journal`               | `tests/package.roc` |  563 | OK     |
| `id-json`                  | `tests/package.roc` |  717 | OK     |
| `id-layout`                | `tests/package.roc` | 2545 | OK     |
| `id-lexicon-ledger`        | `tests/package.roc` |  270 | OK     |
| `id-live`                  | `tests/package.roc` | 1890 | OK     |
| `id-mastermind`            | `tests/package.roc` |  307 | OK     |
| `id-midway-kit`            | `tests/package.roc` |  742 | OK     |
| `id-odds`                  | `tests/package.roc` |  438 | OK     |
| `id-orb-merge`             | `tests/package.roc` |  491 | OK     |
| `id-pathfinding`           | `tests/package.roc` | 1600 | OK     |
| `id-pdf`                   | `tests/package.roc` | 1584 | OK     |
| `id-pig`                   | `tests/package.roc` |  449 | OK     |
| `id-pong`                  | `tests/package.roc` |  491 | OK     |
| `id-portions`              | `check:package.roc` |  196 | OK     |
| `id-prism-match`           | `tests/package.roc` |  722 | OK     |
| `id-programmer-calculator` | `tests/package.roc` |  950 | OK     |
| `id-qr`                    | `tests/package.roc` | 1911 | OK     |
| `id-ratio-recipe`          | `tests/package.roc` |  636 | OK     |
| `id-replay-overlay`        | `tests/package.roc` | 1140 | OK     |
| `id-reversi`               | `tests/package.roc` |  931 | OK     |
| `id-rng`                   | `tests/package.roc` |  892 | OK     |
| `id-roguelike`             | `tests/package.roc` | 1123 | OK     |
| `id-rpg-core`              | `tests/package.roc` | 3430 | OK     |
| `id-runtime`               | `tests/package.roc` | 4827 | OK     |
| `id-scene`                 | `tests/package.roc` | 2695 | OK     |
| `id-schedule`              | `tests/package.roc` | 1732 | OK     |
| `id-semver`                | `tests/package.roc` | 1963 | OK     |
| `id-sim-sdk`               | `tests/package.roc` | 5297 | OK     |
| `id-skill-cooldown`        | `tests/package.roc` |  598 | OK     |
| `id-snake`                 | `tests/package.roc` |  677 | OK     |
| `id-social`                | `tests/package.roc` | 1980 | OK     |
| `id-solitaire`             | `tests/package.roc` | 1591 | OK     |
| `id-spatial`               | `tests/package.roc` | 2919 | OK     |
| `id-sprites`               | `tests/package.roc` |  613 | FAIL   |
| `id-star-sector`           | `tests/package.roc` |  497 | OK     |
| `id-starter-witness`       | `check:package.roc` |  214 | OK     |
| `id-sync`                  | `tests/package.roc` | 4883 | OK     |
| `id-tetromino`             | `tests/package.roc` |  631 | OK     |
| `id-text-tools`            | `tests/package.roc` | 1216 | OK     |
| `id-tower-shift`           | `tests/package.roc` |  271 | OK     |
| `id-ui`                    | `tests/package.roc` |  931 | OK     |
| `id-ui-widgets`            | `tests/package.roc` | 2641 | OK     |
| `id-unit-converter`        | `tests/package.roc` | 1008 | OK     |
| `id-utility-kit`           | `tests/package.roc` | 2471 | OK     |
