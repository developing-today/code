# id-axiom-rules

`WordRules.scan` extracts positive noun–IS–property rules from a typed
row-major word grid, up to 16×16. Rules are read to the right or down,
never across an edge or backward. The result records each occurrence
independently, ordered by origin and with across before down at a shared
origin. Re-scan after a tile moves to find the current written rules.
`WordRules.scan` is only the text scanner; rule evaluation, object movement, and word-tile shifting live in `Arena`, `Motion`, and `WordBoard`.

`Arena.enabled` checks a current positive trait. `Arena.won` checks
whether a controlled object shares a cell with a distinct goal object.
Two listed objects may share a noun and location, but a single object with
both traits cannot win by itself. Use the freshly scanned rules each turn
so breaking a word rule immediately removes its effect. Object movement lives in `Motion.step` and word-tile shifting lives in
`WordBoard.shift`.

Motion.step moves one controlled object through a bounded board, allowing a chain of single pushable occupants. Solid objects and borders refuse the whole move. Passive objects may share a destination. Word tiles do not move in this slice.

WordBoard.shift moves one word to an adjacent blank and returns the newly scanned rules. An overlapping goal can appear or disappear immediately as a rule is made or broken. Object movement remains separate.

## Exported types & bounds

- **`WordRules`**: `Bounds` (`{ columns, rows }`, 1–16 each), `Noun` (`Avatar`, `Crate`, `Gate`, `Wall`), `Property` (`Controlled`, `Pushable`, `Solid`, `Goal`), `Token` (`Blank`, `Is`, `Subject(Noun)`, `Trait(Property)`), `Axis` (`Across`, `Down`), `Occurrence` (`{ noun, property, origin, axis }`), `Failure` (`InvalidBounds`, `InvalidTiles`).
- **`Arena`**: `Object` (`{ noun, cell }`), `Failure` (`TooManyRules` > 448, `TooManyObjects` > 256, `InvalidCell` >= 256).
- **`Motion`**: `Direction` (`North`, `East`, `South`, `West`), `Failure` (`InvalidBoard`, `InvalidActor`, `NotControlled`, `Blocked`).
- **`WordBoard`**: `Changed` (`{ tiles, rules }`), `Failure` (`InvalidBoard(WordRules.Failure)`, `Outside`, `NotAdjacent`, `EmptySource`, `Occupied`).

## Scheduled CI coverage

Scheduled validation for `id-axiom-rules` and the `pkgs/id` workspace is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via:

- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, with `5`–`180` minute per-job timeouts)
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `10`–`360` minute per-job timeouts)
