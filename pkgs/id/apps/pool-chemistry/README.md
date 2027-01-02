# Pool Chemistry Calculator

Enter `dose` followed by three whole non-negative integers: the pool volume in litres (`100` to `1000000`) and the current and target free-chlorine levels in whole tenths of a ppm (`0` to `100`, representing `0.0` to `10.0` ppm). For example, `dose 30000 10 30` raises a 30,000 litre pool from 1.0 to 3.0 ppm (the calculator prints the resulting grams; that worked example is a calculator fixture, not a Pool Rescue round).

A target at or below the current level reports `0.0 ppm` and `0 g` with no dose needed. Inputs are single-line and limited to 300 UTF-8 bytes (multiline input is rejected). Invalid entries leave the previous calculation intact. Always follow the safety ordering note in the results: never mix chlorine products, and add chemicals to water, never water to chemicals.

## Commands and snapshots

- `dose <litres> <current_tenths> <target_tenths>` — calculate the 65% calcium hypochlorite dose rounded half-up to the nearest gram.
- `example` — load `dose 30000 10 30`.
- `reset` — clear the current calculation and workspace. Pool Rescue setup is never dropped: level and best score survive, and a run in progress (or just finished) restarts at the same level with new pools.
- `help` — display usage help and the sample command.

`snapshot` saves the legacy calculator state in plain text (empty, the space-joined `dose ...` command words, or a `ws1` workspace block), with Pool Rescue state appended additively as described below. `restore` replays those legacy forms exactly as before and falls back to the initial empty state for anything malformed.

### Records & Status-Wrapped Snapshots

- **Records (`core/App.roc:72-73`):** `records = |model| Panel.records(panel(model))` delegates to [`Panel.records`](../../packages/id-app-kit/Panel.roc) (`Panel.roc:189-190, 202-227`), emitting JSON with `app_id` (`"pool-chemistry"`), `message` (`Str`), `ok` (`Bool`), and `lines` (`List(Str)`), with a `"{}"` fallback if JSON encoding fails.
- **Status-wrapped snapshots (`core/App.roc:21`):** `program = Panel.keep_status(...)` (`Panel.roc:154-200`) appends `\n#status <1|0> <escaped_message>` to `program.snapshot` so `restore` preserves `message` and `ok` whenever the inner snapshot body round-trips cleanly, while continuing to accept legacy snapshots without a `#status` suffix.

## Pool Rescue challenge mode

`challenge` starts Pool Rescue, an arcade dosing drill. The `GOAL` and `DANGER` lines are on screen even while idle, above a state-aware `Buttons: [Challenge] [Help]` row: clear 8 of 10 rounds before 3 lives run out. Every declared button label works typed verbatim, bracketed (`[Hint]`), or in any case (`hInT`) in the text box and the terminal alike; verbs and known sub-verbs are canonicalised to one lowercase spelling before anything is recorded, while preset names keep their case. Each round shows a pool volume and a free-chlorine rise (shock rounds 4, 8 and 10 need a much bigger rise), the live score/lives/streak/tries, the grade pace (at level 1: S 1450+ hint-free with at least 2 lives left, A 1050+ with at most 3 hints, B 650+, else C; the bars rise with the per-clear level bonus so higher levels do not make S easier, and clearing every round on the third try earns A, not S), and `DANGER` warnings on the last life, the last try, the must-clear-every-remaining-round point, and the wild-overdose rule; `answer <grams>` — or a bare number while a round is live — guesses the grams of 65% calcium hypochlorite, checked against the same dose formula as the calculator within a tolerance that tightens as rounds and levels escalate. Three tries per round: a failed or skipped round costs a life, and a wild overdose (at least twice the exact dose) costs an extra life on the spot. Correct answers score for spare tries, streaks of consecutive cleared rounds (a wrong guess forfeits the spare-tries bonus but does not break the streak; only a failed or skipped round does), shock rounds 4 and 8, and a rescue bonus on the eighth clear (the round-10 shock pays that rescue bonus instead of a shock bonus, so deliberately failing early rounds to reach round 10 can match a perfect run's 1600 at level 1 but, with one life left, cannot take grade S). `hint` (one per round) names the four-tolerance-wide bucket the exact dose falls in — never a range centred on it, so averaging the ends cannot recover the answer, and wide enough that no single guess is guaranteed to land within tolerance of every dose in it — for 40 points, taken from the score or held as debt against upcoming awards if the score cannot cover it (unpaid debt carries past a small award instead of being forgiven, and hinting is refused at the 10000 pt debt cap). Hint debt and the hint count survive restart, reset, quit-and-resume, and retry after a loss, so none of those refunds a hint or launders the grade; only advancing a level after a win earns a clean hint sheet (debt still carries). While a round is live the calculator result is masked and the calculator and the whole workspace are locked — `dose`, `example`, `history`, `presets`, `compare`, `export`, `pin`, `preset …`, `undo` and `redo` are refused with an `ERROR:` explanation, because saved dose summaries would print the exact answer for free and make the hint cost pointless; everything unlocks between runs, and workspace undo after a loss only moves the calculator, never resurrects the run. Winning or losing grades the run S/A/B/C; `next` then starts a harder level after a win or retries the same level after a loss (during a round it skips that round for a life), `challenge` restarts the current level, and `quit` (or `quit challenge`) returns to the calculator. Restarts, retries, quits and resets reshuffle the pools (the seed advances) so memorised exact doses from an abandoned run do not replay, and the best score is kept even when a run is abandoned mid-way. Unknown or malformed commands, bare numbers with no round live, extra arguments (including `reset now` / `example please`), junk with embedded brackets (`[chall]enge`, `[[Hint]]`, `answer [3]6` — only one balanced outer bracket pair is stripped), and multiline input all get loud `ERROR:` feedback and leave the run untouched. While a round is live the view ends in `Buttons: [Challenge] [Hint] [Next] [Quit] [Help]`; the win/lose screens drop the dead `[Hint]` button and show `Buttons: [Challenge] [Next] [Quit] [Help]`.

Rounds derive deterministically from the program seed, level and round number, and different seeds deal different pools. Snapshots stay additive: the legacy calculator snapshot (empty, a `dose …` command, or a `ws1` workspace block) is written exactly as before, with Pool Rescue state appended as one extra `pool-rescue-v1` tab-separated line only when a run, level, best score, seed, quit state, or carried hint debt/count needs remembering. While a round is unresolved the exact dose is masked out of that line, so a snapshot taken after a wrong guess is not a free oracle (legacy lines that still carry it restore with it masked). Legacy snapshots without the line restore exactly as they always did, and forged or unreachable challenge lines — a score, best score, or last award above the reachable maximum for the cleared count, rounds played, and level (seven clears at level 1 can pay at most 1300, not the 2100 a loose per-round cap would accept), a free hint, cleared rounds that do not fit inside the rounds played, feedback that does not match the phase or last guess, or a last exact dose the seed/level/round would not produce — are rejected rather than restored into a broken or inflated run.

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), platform entrypoints, and build scripts:

| Field                                       | Declared value                                                                                                     | Verified source                                                                                                          |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------ |
| `[app].id` / `name` / `version`             | `pool-chemistry` / `Pool Chemistry Calculator` / `0.1.0`                                                           | `app.toml:2-4`, [`core/App.roc`](core/App.roc) (`core/App.roc:225-226` `title`, `app_id`)                                |
| `[app].description`                         | Chlorine dosing amounts to reach a target free-chlorine level for a given pool volume, with safety ordering notes. | `app.toml:5`                                                                                                             |
| `[app].primary_genre` / `genres`            | `calculator` / `["calculator", "everyday-tool"]`                                                                   | `app.toml:6-7`                                                                                                           |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                           | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`pool-chemistry.wasm`) |
| `[interfaces.web].mode` / `route`           | `adapter` / `/pool-chemistry`                                                                                      | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                         |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`          | `app.toml:18` (8 platforms)                                                                                              |
| `[platforms].default_surface` / `line_mode` | `semantic` / `true`                                                                                                | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc), [`stdio/build.sh`](stdio/build.sh) (`pool-chemistry-stdio`)        |
| `[platforms].wasm_bundle`                   | `web/pool-chemistry-web.wasm`                                                                                      | `app.toml:21`, [`web/build.sh`](web/build.sh) (`--output=pool-chemistry-web.wasm`)                                       |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                      | `app.toml:22-23`, [`core/App.roc`](core/App.roc) (`core/App.roc:35-36` `wants = \|_model\| "{}"`)                        |

Verified line-by-line on `2027-01-02T01:21:33Z` (`2027-01-01T19:21:33-06:00`, `base_sha` `df5c6d5f54`, producer `Gemini`, seed `Gemini|2027-01-02T01:21:33Z`) against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc) (1787 lines, 58 col-0 `expect` checks at `L1280-1783`, `program` `L11-21`, `stdio_program` `L23-33`, `wants` `L35-36`, `records` `L72-73`, `title` `L225`, `app_id` `L226`), platform entrypoints (`program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`), build scripts (`program/build.sh:16`, `web/build.sh:16,23`, `stdio/build.sh:14`), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (0 code drift; producer-complete and statically audited, `compiled_by_producer: false`).
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                      | `app.toml:22-23`, `wants = \|_model\| "{}"` at `core/App.roc:35-36` (`58` inline `expect` checks)                        |

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) and verified against [`core/App.roc`](core/App.roc) and the platform adapters:

- **Identity & genres:** `id = "pool-chemistry"`, `name = "Pool Chemistry Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/pool-chemistry"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/pool-chemistry-web.wasm"`
- **Purity & permissions (`app.toml:22-23`):** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `core/App.roc:35-36` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol); `58` inline `expect` checks)
- **Adapter bindings & Host ABIs:** [`program/main.roc`](program/main.roc) exports `App.program` (`core/App.roc:11-21`) against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`, including `plaza_abi_version() -> 1` and paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md); [`web/main.roc`](web/main.roc) exports `App.program` (`core/App.roc:11-21`) against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) targeting the Web Wasm ABI v1 (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md); [`stdio/main.roc`](stdio/main.roc) exports `App.stdio_program` (`core/App.roc:23-32`) against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) targeting the native `x64musl` and `arm64musl` stdio host (built as `x64musl` by `stdio/build.sh`) in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md))

## Checks

From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/pool-chemistry/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pool-chemistry/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pool-chemistry/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pool-chemistry/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pool-chemistry/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/pool-chemistry/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pool-chemistry/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pool-chemistry/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pool-chemistry/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app pool-chemistry
```

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `dose 30000 10 30`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header (falling back to the initial state on malformed snapshots). Terminal output via `stdio_view` is escape-free ASCII wrapped to at most 78 columns.

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [ID Roc Game Workflow](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) plus manual `workflow_dispatch`.
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks (scheduled daily at `41 8 * * *` UTC plus manual `workflow_dispatch`).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
