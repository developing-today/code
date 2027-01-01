# LoRa Link Budget

Work out whether a radio link closes. Enter transmit power, both antenna gains, receiver sensitivity and frequency, and the app adds up the link budget and turns it into a free-space range. Add a path length to see the path loss, the received power, the margin and the first Fresnel zone to keep clear.

Enter one command at a time. The same commands work on the web, stdio and program hosts, and `example`, `help` and `reset` work everywhere.

- `link 14 2 2 -137 915`: transmit power in dBm, transmit and receive antenna gains in dBi, receiver sensitivity in dBm, and frequency in MHz.
- `distance 10`: path length in km, up to 10,000 km.
- `loss 2`: cable and connector losses in dB.
- `fade 10`: fade margin in dB.
- `example` loads the worked example below; `clear` drops the radio setup; `play` starts the challenge campaign described at the end.

Worked example: 14 dBm with two 2 dBi antennas and a −137 dBm receiver gives a 155.0 dB budget. At 915 MHz the free-space path loss is 20 log10(d km) + 20 log10(f MHz) + 32.4478 dB, so free space would carry the link about 1,466 km. Over 10 km the path loss is 111.7 dB, the signal arrives at −93.7 dBm with 43.3 dB to spare, and the first Fresnel zone at mid-path has a 28.6 m radius, of which 17.2 m (60%) should be clear.

Free space ignores terrain, the curve of the Earth and obstacles, so real ranges are much shorter. Use the fade margin and the Fresnel clearance to judge a real path. Every result uses integer fixed-point arithmetic, and the app makes no network requests. A rejected command keeps the last result.

## Platforms and build

Declared in `app.toml` (`id = "lora-link-budget"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/lora-link-budget"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/lora-link-budget-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"`)
- **Tests:** 34 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lora-link-budget/core/main.roc  # 34 inline expect checks in core/App.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/lora-link-budget && bash program/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/lora-link-budget && bash web/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/lora-link-budget && bash stdio/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/lora-link-budget && node test-web.mjs'
```

## Challenge campaign

An 8-job arcade campaign over the same link-budget math. Every job wants
one exact whole-number answer in dB; the host seed rotates the job order
(seed 0 is the original order). No answer key is published here - work
each job from its prompt.

- **Goal and buttons:** the view always shows a `GOAL` line and a declared,
  state-aware `Buttons:` row (for example `Buttons: [Answer] [+] [-] [Up]
[Down] [Hint] [Score] [Quit] [Reset]` while a job is live). Every label
  works verbatim typed in the state where it is shown, case- and
  bracket-insensitively (`[Play]`, `PLAY` and `play` are the same command),
  and the Panel actions send the same words. Aliases (`start`, `clue`,
  `guess`, `more`, `stop`, ...) fold to the same verbs before anything is
  recorded. A known verb with stray extra words, a bad answer number or an
  unknown command is refused with a `NOTICE`, changes nothing and never
  uses a try.
- **Commands:** `play` starts a campaign; `next` restarts after a win or
  loss. `answer <n>` commits an answer, a bare number does the same
  mid-job, and `+`/`-`/`up`/`down` adjust a pick that plain `answer`
  commits. `hint` gives up to 3 staged hints per job (method,
  substitution, range - never the exact value), `undo` takes back a pick
  move only, `score` reports standing, and `quit` leaves the campaign.
  `reset` restarts the campaign keeping the radio setup, seed order and
  hint debt (while idle it changes nothing); `clear` drops the radio.
- **Scoring and escalation:** clearing a job awards
  `50 + 25xround + 25xunused tries + 10xstreak`; rounds 6-8 allow only 2
  tries (earlier rounds 3) and a miss costs `10 + 5x(round-1)` points,
  floored at 0. Hints cost 15 points each at once - as debt when the score
  cannot pay, repaid from the next award and surviving undo, quit and
  reset - and stay spent across a life loss. Running out of tries costs
  one of 3 lives and retries the job without revealing its answer;
  running out of lives ends the campaign. Clearing all 8 jobs wins (a
  flawless run scores 1905) with a grade from S to D; a loss grades F.
  `DANGER` warnings flag the last try, the last life and the final round.
- **Calculator interplay:** the calculator and `example` are paused
  mid-job and their rows are hidden until the job ends, so a result worked
  out before play can never answer a job. Using the calculator, `example`
  or `clear` after a win or loss keeps the finished campaign and its
  grade; `next`, `quit` or `reset` move on from it.
- **Persistence:** during/after a campaign, `snapshot` appends one
  `game ...` suffix record (level, score, lives, tries, status, hints,
  streak, pick, the pick-only undo state, seed offset and hint debt), and
  an idle seed/debt rides in a `setup ...` record, so host saves restore
  the whole game. Legacy calculator snapshots without either record -
  and the older 8- and 17-field game suffixes - restore unchanged.
  Challenge state cannot be typed in as a command, impossible scores and
  states are rejected, and a malformed save starts fresh with a notice
  instead of failing silently.

## Host ABI & Platform Contracts

- **Canonical ABI specs:** [`roc-world` ABI](../../examples/roc-world/ABI.md), [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), [`roc-stdio` host guide](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
- **Manifest (`app.toml`):** `id = "lora-link-budget"`, `name = "LoRa Link Budget"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/lora-link-budget"`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/lora-link-budget-web.wasm"`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Target bindings:** `program/main.roc` (`App.program` on `roc-world`), `web/main.roc` (`App.program` on `roc-web-wasm`), and `stdio/main.roc` (`App.stdio_program` on `roc-stdio`)
- **Purity & host wants:** `purity = "pure"`, `permissions = []`; `core/App.roc:84-85` declares `wants = |_model| "{}"` under [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (no host capability requests or runtime ABI drift)

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T15:17:43Z` (`2027-01-01T09:17:43-06:00`)
- **Base commit:** `52da781aba13df523821cee80aabba60da4c92a2`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T15:17:43Z|2027-01-01T09:17:43-06:00`
- **Manifest status:** 0 code/manifest drift across `app.toml`, `core/App.roc`, and this `README.md`.
- **Verified manifest fields:** `id = "lora-link-budget"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/lora-link-budget"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/lora-link-budget-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Static source verification:** 34 inline `expect` declarations in `core/App.roc`; `wants` at lines `84-85` matches `wants = |_model| "{}"`. Not compiled by producer (`compiled_by_producer: false`).
