# Drive Time

[Open Drive Time](https://id-launchpad.developing-today.workers.dev/try/#drive-time) or enter `drive 22:15 180 60 30`. Leave at 22:15 for a 180-mile drive averaging 60 mph. With 30 minutes of breaks you arrive at 01:45 the next day.

Enter departure in 24-hour HH:MM format, distance in miles (0.01–99999.99), average speed in mph while moving (1–999.99) and total planned stop time in whole minutes (0–1440). Driving time rounds up to a whole minute. The result keeps the departure time zone and omits clock changes. It does not query traffic or routing services.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. Declared in `app.toml` (`id = "drive-time"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/drive-time`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/drive-time-web.wasm"`, `purity = "pure"`, `permissions = []`), the same local Roc program runs across all 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`); `core/App.roc` returns `wants = |_model| "{}"` and includes 28 inline `expect` tests.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

