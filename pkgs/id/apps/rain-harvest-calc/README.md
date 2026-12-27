# Rainwater Harvesting Calculator

Enter `yield 50 20 90` for a catchment yield: 50 m² of roof in 20 mm of rain at 90% collection efficiency yields 900.0 litres (one millimetre of rain on one square metre is one litre).

Enter `size 100 14` to size storage for a dry spell: using 100 litres a day over a 14-day garden target needs 1400 litres of storage, seven standard 200-litre barrels (rounded up via integer ceiling division). Enter `flush 50` for a first-flush diverter volume: diverting the first 0.5 mm of rain over a 50 m² roof takes 25.0 litres.

## Validation & arithmetic

Each command must be a single line of at most 200 UTF-8 bytes. Invalid entries leave the previous result intact.

- `yield <area_m2> <rain_mm> <efficiency_pct>`: roof area > 0 m² (up to 1 decimal), rainfall > 0 mm (up to 1 decimal), whole efficiency 1–100%; rounded half-up to tenths of a litre.
- `size <daily_litres> <dry_days>`: whole daily use 1–100,000 litres, whole dry spell 1–365 days.
- `flush <area_m2>`: roof area > 0 m² (up to 1 decimal); integer half of tenths of a litre.

## Hosts and checks

Use `example` (runs `yield 50 20 90`), `help`, or `reset` to start over. A host can save the snapshot string, which stores the last accepted `yield`, `size`, or `flush` command in plain text (`restore` replays valid prefixed commands and falls back to the initial state otherwise).

- **Route:** `/rain-harvest-calc` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/rain-harvest-calc-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` emits `{}`)

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Challenge mode

Type `play` for the 8-job arcade challenge: exact litres (and one barrel count) for eight escalating catchment, storage and first-flush jobs. Answer exactly with
`answer <n>` (or a bare number, or set a pick with `+`/`-` then `answer`);
too low falls short and too high overshoots. Three tries per job, three
lives per campaign, streak bonuses, and three staged `hint`s per job that
shave 15 points each off the award. `undo` takes back one move, `next`
restarts after a win or loss (final grade S/A/B/C), and `quit` returns to
the calculator, which is paused mid-job. The declared button row
(`[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]`) and Panel
actions drive the same commands as the text box and terminal. A running
campaign is carried in the snapshot as a trailing `game ...` record;
legacy calculator snapshots restore unchanged.
