# LoRa Link Budget

Work out whether a radio link closes. Enter transmit power, both antenna gains, receiver sensitivity and frequency, and the app adds up the link budget and turns it into a free-space range. Add a path length to see the path loss, the received power, the margin and the first Fresnel zone to keep clear.

Enter one command at a time. The same commands work on the web, stdio and program hosts, and `example`, `help` and `reset` work everywhere.

- `link 14 2 2 -137 915`: transmit power in dBm, transmit and receive antenna gains in dBi, receiver sensitivity in dBm, and frequency in MHz.
- `distance 10`: path length in km, up to 10,000 km.
- `loss 2`: cable and connector losses in dB.
- `fade 10`: fade margin in dB.

Worked example: 14 dBm with two 2 dBi antennas and a −137 dBm receiver gives a 155.0 dB budget. At 915 MHz the free-space path loss is 20 log10(d km) + 20 log10(f MHz) + 32.4478 dB, so free space would carry the link about 1,466 km. Over 10 km the path loss is 111.7 dB, the signal arrives at −93.7 dBm with 43.3 dB to spare, and the first Fresnel zone at mid-path has a 28.6 m radius, of which 17.2 m (60%) should be clear.

Free space ignores terrain, the curve of the Earth and obstacles, so real ranges are much shorter. Use the fade margin and the Fresnel clearance to judge a real path. Every result uses integer fixed-point arithmetic, and the app makes no network requests. A rejected command keeps the last result.

## Platforms and build

Declared in `app.toml` (`id = "lora-link-budget"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/lora-link-budget"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/lora-link-budget-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"`)
- **Tests:** 18 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Challenge mode

Type `play` for an 8-round challenge over this calculator's own maths:
guess the exact whole-number answer (`guess <n>` or a bare number, or move
the pick with `+`/`-` and commit with `guess`). Three tries a round, three
lives a campaign; `hint` shaves the award, streaks raise it, `next`
restarts after a win or loss, `quit` leaves. The calculator pauses while a
round is live. Buttons for Play/Guess/Hint/Next are declared for the
default-controls deck; text input and the Quake terminal drive the same
commands.
