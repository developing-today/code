# Brass Darts

Play 101 double-out. Throw three darts per visit and get from 101 to
exactly zero on a double or the center bull. The scoreboard counts
points earned, while Left shows how many points the active player needs.
Overshoot, leave one, or reach zero on the wrong ring and the whole
visit is void (the notice says which). After eight rounds the highest
score (smallest Left) wins if nobody checked out. Joint leaders draw.

The view always shows the goal line, the checkout/setup guide, the pace
needed per visit to finish before the visits run out (it climbs every
round the checkout slips), and a danger line: a bust warning when the
current aim would void the visit, or the nearest rival's remaining
points, called out when a rival is on a finish. Throw notices report
points, visit total, best visit, points left, and drift from the aim.
The end screen names the result (`YOU WIN`, `P<n> WINS`,
`CPU P<n> WINS — you lose`, or `DRAW`) and the winning margin.

Use lowercase `a`/`d` around the standard clockwise board and `w`/`s` to switch
rings. Lowercase `x` throws. Singles, doubles and triples score one, two and three
times the sector value. Outer bull scores 25 and center bull 50.
Throws can drift into adjacent sectors or slide to singles. The bull has
no sector, so `a`/`d` there explain themselves instead of doing nothing.

A new game starts with 1 human player (`humans = 1`, seats 2–4 CPU) at **Normal**
difficulty (`difficulty = 2`), with `seed % 2147483646`. Before the first throw
(`path == ""`), lowercase `u` cycles 1–4 local players (`1 -> 2 -> 3 -> 4 -> 1`)
and lowercase `v` cycles CPU difficulty (`Normal -> Hard -> Easy -> Normal`);
after the first throw setup is locked and `u`/`v` say so. CPU accuracy is
47% on Easy (favoring singles), 68% on Normal (preferring big triples), and
82% on Hard (setting up finishes); human throws land on aim 90% / 82% / 72%
on Easy / Normal / Hard. Lowercase `b` auto-aims and throws once for a human
seat, `c` advances one CPU dart, and `f` fast-forwards all CPU darts until a
human seat or the end of the match. Human inputs on CPU turns (and `c`/`f` on
human turns, and unknown keys) get an explanatory notice instead of silence.

`r` or `reset` restarts the same seed **keeping the chosen humans and
difficulty**. At the end of a match, `n` starts the next match on the next
seed with the same setup; after a human win the difficulty escalates one
step (capped at Hard), while a CPU win or draw keeps the level for a retry.

Every view ends with a declared button row for the default-controls deck,
text box, and Quake terminal, listing only actions that work right now,
e.g. `Buttons: [u] humans  [v] difficulty  [a] sector-  [d] sector+
[w] ring+  [s] ring-  [x] throw  [b] auto  [r] restart` at setup,
`Buttons: [c] CPU dart  [f] fast-forward  [r] restart` on a CPU turn, and
`Buttons: [n] next match  [r] restart  [reset] replay seed` at the end.
Keyboard/text input works exactly as before.

## State, Records, and Snapshots

- **Snapshots:** unchanged `B4` format, so legacy snapshots restore exactly as before: `snapshot` emits `B4<seed+10000000000><humans><difficulty><10+cursor><path>` (odd length `17..=209` bytes: 2-byte `B4` prefix, 11-digit offset seed, 1-digit `humans` `1..4`, 1-digit `difficulty` `1..3`, 2-digit offset cursor, and 2-digit codes per committed throw). `restore` replays committed throws (CPU darts via the same policy aim, so fast-forwarded matches replay identically) and falls back to `init(0)` unless `snapshot(candidate) == text`, which rejects crafted prefixes, out-of-range setup/cursor digits, invalid throw codes, CPU codes that are not the policy aim, and trailing codes after the match ends. Transient feedback notices (unknown key, locked setup, match over) are not saved; a restored game shows the last throw's notice.
- **Records & Wants:** `records` emits JSON with `p1`, `p2`, `p3`, `p4`, `humans`, `difficulty`, `seat`, `cpu`, `score`, and `app_result` (`app_id: "brass-darts"`, `result_kind: "match"`, `players: ["p1","p2","p3","p4"]`, `score`, `outcome` in `"in_progress" | "draw" | "p1" | "p2" | "p3" | "p4"`, `summary`). `wants` returns `{"v":1,"subscribe":[],"requests":[]}`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "brass-darts"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/brass-darts`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`). `platforms.supported` declares all 8 targets: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (the five line-mode gateway targets share the `roc-world` program via `line_mode = true`):

| Platform       | Entrypoint         | Build script            | Output                     |
| -------------- | ------------------ | ----------------------- | -------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/brass-darts.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/brass-darts-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/brass-darts-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text view. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```
