# Solar Tilt Planner

Enter `plan` followed by the latitude in degrees and the offset in degrees east of your time-zone meridian. For example, `plan 40 5` at latitude 40° gives a winter tilt of 55° (latitude + 15), a summer tilt of 25° (latitude − 15, never below zero) and a year-round tilt of 40°. Five degrees east of the meridian moves solar noon 4 × 5 = 20 minutes earlier, to 11:40 clock time before any daylight-saving shift.

## Validation & limits

Each command must be a single line of at most 300 UTF-8 bytes. Invalid entries leave the previous plan intact.

- `plan <latitude> <east_offset>`: whole numbers only — latitude `1` to `70` degrees, east offset `0` to `60` degrees.
- Shading guidance: keep panels clear of shade between 09:00 and 15:00 solar time for the best yield.

## Hosts and checks

Use `example` (runs `plan 40 5`), `help`, or `reset` to start over. A host can save the snapshot string, which stores the last accepted `plan` command in plain text (`restore` replays valid `plan ` prefixed commands and falls back to the initial state otherwise).

- **Route:** `/solar-tilt-planner` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/solar-tilt-planner-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` emits `{}`)

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
