# Cron & systemd Timer Explainer

Paste a cron line or a systemd `OnCalendar` expression and read what it
means in plain words, with the next five times it runs after a moment you
choose. Everything is worked out in UTC; nothing is scheduled.

```text
from 2026-12-11T10:00
cron 0 9 * * 1-5
```

reads `09:00 Monday–Friday`, and the first run after Friday 2026-12-11
10:00 is Monday 2026-12-14 09:00.

## Commands

| Command                                        | What it does                                                                                                                                                                                               |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cron <minute> <hour> <day> <month> <weekday>` | Five cron fields with `*`, values, `a-b` ranges, `,` lists, `/` steps and three-letter names (`JAN`, `mon`). Weekday 0 and 7 are both Sunday.                                                              |
| `cron @daily`                                  | `@yearly`, `@annually`, `@monthly`, `@weekly`, `@daily`, `@midnight` and `@hourly`. `@reboot` has no run time.                                                                                             |
| `timer <OnCalendar>`                           | `[weekdays] [year-month-day or month-day] [hour:minute[:second]]` with `..` ranges, `,` lists and `/` steps, or `minutely`, `hourly`, `daily`, `weekly`, `monthly`, `yearly`, `quarterly`, `semiannually`. |
| `from <time>`                                  | List runs after a UTC time: `2026-12-11`, `2026-12-11T10:00` or `2026-12-11T10:00:00Z`.                                                                                                                    |
| `example`, `help`, `reset`                     | The worked example, the help line, and a fresh start.                                                                                                                                                      |

## Two rules worth knowing

- When cron sets both the day of month and the day of week, a day runs if
  either matches, so `0 0 13 * 5` runs on every 13th and every Friday.
- systemd runs on a day only when the weekday and the date both match, so
  `Fri *-*-13 00:00` runs on Friday the 13th alone.

Runs are searched up to twelve years ahead; `0 0 31 2 *` has none.

## Not supported

Time zones in `OnCalendar`, `~` last-day dates, `L`, `W` and `#` cron
extensions, and seconds or year fields in cron lines.

## Platforms and build

`app.toml` declares `roc-world`, `roc-web-wasm`, and `roc-stdio` at route `/cron-explain` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/cron-explain-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
