# id-midway-kit

The save, replay and result plumbing that seeded one-seat Midway games share.
It is pure Roc: it reads no clock, file or host, and depends only on
[id-json](../id-json/README.md) for string escaping.

```roc
import kit.Tape
import kit.Record

snapshot = |m| Tape.write("WT1", m.seed, m.difficulty, m.path)
restore = |text| Tape.replay(text, "WT1", { seeds: 90, levels: 3, budget: 900 }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)
records = |m| Record.completion({ app_id: "window-tax", title: "Window Tax", phase: m.phase, level: level_name(m), difficulty: m.difficulty, score: points(m), fields: [{ name: "marks", value: m.marks }] })
```

## Tape

A save is a tag, the seed plus 10 as two digits, the level as one digit, then
every key the game accepted. Seeds therefore run from 0 to 89 and levels from 1
to 9.

- `Tape.write(tag, seed, difficulty, keys)` builds that text.
- `Tape.read(text, tag, limits)` reads it back. It returns `Err(BadLength)` for
  a text shorter than the header or longer than the header plus
  `limits.budget` keys, `Err(WrongTag)` for another tag, `Err(BadSeed)` for a
  seed at or past `limits.seeds`, and `Err(BadLevel)` for a level outside 1 to
  `limits.levels`.
- `Tape.play(state, keys, step)` feeds each byte of `keys` to `step` as a
  one-character key.
- `Tape.replay(text, tag, limits, start, step, snapshot)` reads the header,
  starts that game, replays the keys, and returns the state only when it saves
  back to exactly the same text. Any other text, including a tape with a key
  the game would ignore, returns `Err(Refused)`, so a game falls back to its
  fresh start with `?? init(0)`.

## Record

`Record.completion(c)` renders the record a Midway playthrough reads: one
human seat, the level, the score as `score` and `p1`, the game's own numeric
fields in the order given, and an `app_result` whose summary reads
`<title> <phase> on <level>, <score> points`. Every text is escaped as a JSON
string.

## Consumers

Lantern Logic, Window Tax and Mirror Market use both modules. The consumer
tests are in [tests/Consumer.roc](tests/Consumer.roc); run them with
`roc test packages/id-midway-kit/tests/package.roc`. Issue #29525 tracks moving
the other games that copy this code.
