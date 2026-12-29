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

`Motion.step` moves one controlled object through a bounded board, allowing a chain of single pushable occupants. Solid objects (even if also `Pushable`), borders, and cells containing more than one `Pushable` object refuse the whole move atomically with `Blocked`. Passive objects may share a destination. Word tiles do not move in this slice.

`WordBoard.shift` moves one word to an adjacent blank and returns the newly scanned rules. An overlapping goal can appear or disappear immediately as a rule is made or broken. Object movement remains separate.

## Exported modules, signatures & bounds

[`package.roc`](package.roc) exposes `[WordRules, Arena, Motion, WordBoard]`:

- **[`WordRules`](WordRules.roc)**: `Bounds` (`{ columns : U64, rows : U64 }`, 1–16 each), `Noun` (`Avatar`, `Crate`, `Gate`, `Wall`), `Property` (`Controlled`, `Pushable`, `Solid`, `Goal`), `Token` (`Blank`, `Is`, `Subject(Noun)`, `Trait(Property)`), `Axis` (`Across`, `Down`), `Occurrence` (`{ noun, property, origin, axis }`), `Failure` (`InvalidBounds`, `InvalidTiles`).
  - `WordRules.scan : Bounds, List(Token) -> Try(List(Occurrence), Failure)`
- **[`Arena`](Arena.roc)**: `Object` (`{ noun : WordRules.Noun, cell : U64 }`), `Failure` (`TooManyRules` > 448, `TooManyObjects` > 256, `InvalidCell` >= 256).
  - `Arena.enabled : List(WordRules.Occurrence), WordRules.Noun, WordRules.Property -> Bool`
  - `Arena.won : List(WordRules.Occurrence), List(Object) -> Try(Bool, Failure)`
- **[`Motion`](Motion.roc)**: `Direction` (`North`, `East`, `South`, `West`), `Failure` (`InvalidBoard`, `InvalidActor`, `NotControlled`, `Blocked`). `InvalidBoard` is returned when `columns` or `rows` is outside `1..=16`, `List.len(rules) > 448`, `List.len(objects) > 256`, or any `object.cell >= bounds.columns * bounds.rows`.
  - `Motion.step : WordRules.Bounds, List(WordRules.Occurrence), List(Arena.Object), U64, Direction -> Try(List(Arena.Object), Failure)`
- **[`WordBoard`](WordBoard.roc)**: `Changed` (`{ tiles : List(WordRules.Token), rules : List(WordRules.Occurrence) }`), `Failure` (`InvalidBoard(WordRules.Failure)`, `Outside`, `NotAdjacent`, `EmptySource`, `Occupied`).
  - `WordBoard.shift : WordRules.Bounds, List(WordRules.Token), U64, U64 -> Try(Changed, Failure)`

## Testing

The package test harness lives in [`tests/package.roc`](tests/package.roc)
(`package [Consumer] { axiom: "../package.roc" }`) with 17 `expect` cases in
[`tests/Consumer.roc`](tests/Consumer.roc) covering `WordRules.scan`,
`Arena.enabled`, `Arena.won`, `Motion.step`, and `WordBoard.shift` (the library
modules in [`package.roc`](package.roc) carry 0 inline `expect` assertions).

```sh
roc test pkgs/id/packages/id-axiom-rules/package.roc
roc test pkgs/id/packages/id-axiom-rules/tests/package.roc
```

## Scheduled CI coverage

Scheduled validation for `id-axiom-rules` and the `pkgs/id` workspace is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via:

- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, with `5`–`180` minute per-job timeouts)
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts)
