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
- **Tests:** 29 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Challenge campaign

An 8-job arcade campaign over the same link-budget math. Every job wants
one exact whole-number answer in dB:

| Job | Prompt | Answer |
| --- | --- | --- |
| 1 | TX 14 dBm, gains 2+2 dBi, sensitivity -137 dBm — link budget? | 155 (14+2+2+137) |
| 2 | TX 10 dBm, gains 2+2 dBi, sensitivity -120 dBm — link budget? | 134 (10+2+2+120) |
| 3 | TX 14, gains 5+5, sensitivity -137, losses 2, fade 10 — usable budget? | 149 (161-12) |
| 4 | TX 17, gains 3+0, sensitivity -125 — link budget? | 145 (17+3+0+125) |
| 5 | TX 14, gains 2+2, sensitivity -140, losses 5, fade 10 — usable budget? | 143 (158-15) |
| 6 | TX 20.5, gains 2.1 and -1.5, sensitivity -120.4 — budget in whole dB, rounded? | 142 (141.5 rounds up) |
| 7 | TX 8, gains 0+0, sensitivity -110, losses 3, fade 6 — usable budget? | 109 (118-9) |
| 8 | TX 22, gains 6+6, sensitivity -142, losses 4, fade 15 — usable budget? | 157 (176-19) |

- **Commands:** `play` (aliases `start`, `begin`, `again`) starts a campaign; `next` restarts after a win or loss. `answer <n>` commits an answer, a bare number (`155`) does the same mid-job, and `+`/`-` (aliases `up`/`down` for ±10, `more`/`less`) adjust a pick that plain `answer` (aliases `guess`, `submit`, `enter`, `go`) commits. `hint` (alias `clue`) gives up to 3 staged hints per job, `undo` takes back one move (answer, hint, or pick change), `score` reports standing, and `quit` (alias `stop`) leaves the campaign. The button row `[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]` shows during/after a campaign, and Panel actions (Play, Answer, Hint, Next, How to use) drive the same commands.
- **Scoring:** clearing a job awards `50 + 25×level + 25×unused tries + 10×streak − 15×hints used`; a miss costs 10 points (floored at 0) and one of 3 tries per job. Running out of tries costs one of 3 lives and retries the job with the exact answer revealed; running out of lives ends the campaign. Clearing all 8 jobs wins (a flawless run scores 1980). `DANGER` warnings flag the last try and the last life.
- **Calculator interplay:** the calculator is paused mid-job (`link`/`distance`/`loss`/`fade` fail until you answer, hint, undo, or quit), so a stale result can never answer a job. Using the calculator (or `example`) after a win or loss clears the campaign; while idle, view and records show the calculator rows exactly as before, with game rows appearing only during/after a campaign.
- **Persistence:** during/after a campaign, `snapshot` appends one `game ...` suffix record (level, score, lives, tries, status, hints, streak, pick, plus the one-step undo state), so host saves restore the whole game; legacy calculator snapshots without the suffix — and the older 8-field game suffix — restore unchanged.
