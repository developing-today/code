# Shift Hours

Open [Shift Hours](https://id-launchpad.developing-today.workers.dev/try/#shift-hours) or enter `shift 22:30 06:15 30 4` in a line-based host. Each of these four overnight shifts includes a 30-minute unpaid break. The result is 7 hours 15 minutes per shift and 29 hours total.

Use 24-hour start and end times in HH:MM form. An earlier end falls on the next day. Equal times are ambiguous and the app refuses them. Breaks are whole minutes from 0 to 1439 and must be shorter than the shift. Enter 1 to 31 identical shifts.

The calculation uses whole wall-clock minutes. It sums those minutes before rounding each displayed decimal to the nearest hundredth of an hour. Clocks changing, pay rules and overtime are outside its scope.

Declared in `app.toml` (`id = "shift-hours"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/shift-hours`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/shift-hours-web.wasm"`, `purity = "pure"`, `permissions = []`), all 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) use the same Roc logic (`wants = |_model| "{}"`, 19 inline `expect` tests in `core/App.roc`). `example` loads the overnight example. `reset` clears it. A snapshot is the last valid command in normalized form. The app uses no network services or device clock.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

