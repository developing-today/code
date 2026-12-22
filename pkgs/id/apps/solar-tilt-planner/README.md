# Solar Tilt Planner

Enter `plan` followed by the latitude in degrees and the offset in degrees east of your time-zone meridian. For example, `plan 40 5` at latitude 40° gives a winter tilt of 55° (latitude + 15), a summer tilt of 25° (latitude − 15, never below zero) and a year-round tilt of 40°. Five degrees east of the meridian moves solar noon 4 × 5 = 20 minutes earlier, to 11:40 clock time before any daylight-saving shift.

Latitude 1 to 70 degrees, offset 0 to 60 degrees east. Invalid entries leave the previous plan intact. Keep panels clear of shade between 09:00 and 15:00 solar time for the best yield.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

### Declared Manifest (`app.toml`)

- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `route = "/solar-tilt-planner"`, `wasm_bundle = "web/solar-tilt-planner-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`)
