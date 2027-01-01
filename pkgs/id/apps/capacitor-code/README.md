# Capacitor and Inductor Code Decoder

Enter `cap 104K` to decode a three-digit capacitor code: the first two digits are the mantissa and the third is the power-of-ten multiplier in picofarads, so `104` is 10 × 10^4 pF = 100 nF, and the optional trailing uppercase letter is the EIA tolerance (`F` = +/-1%, `G` = +/-2%, `J` = +/-5%, `K` = +/-10%, `M` = +/-20%, `Z` = +80%/-20%). Enter `ind 221` to decode an inductor code the same way in microhenries: `221` is 22 × 10^1 = 220 uH.

Codes are exactly three digits plus one optional uppercase tolerance letter (lowercase tolerance letters are rejected). Capacitors format exact multiples of 1,000,000 pF as `uF` and exact multiples of 1,000 pF as `nF` (otherwise `pF`); inductors format exact multiples of 1,000 uH as `mH` (otherwise `uH`). Inputs are single-line and limited to 160 UTF-8 bytes (multiline input is rejected). Invalid entries leave the previous decoding intact.

## Arcade challenge

Type `challenge` (or `challenge 7` to pick a seed, 0–99999) to play eight deterministic escalating rounds: plain capacitors, then codes whose tolerance letter must be named, then inductors, then big values. The view shows the live seed, round, score, strikes, goal, question code, and the expected unit (`DANGER` at two strikes). Answer with `answer <value>`: a plain number is in the shown base unit (pF for capacitors, uH for inductors), or attach/space a unit — `answer 100000`, `answer 100nF`, `answer 100 nF`, and `answer 0.1uF` are all the same capacitor answer (`pF`/`nF`/`uF` for capacitors, `uH`/`mH` for inductors; lowercase `pf`/`nf`/`uf`/`uh`/`mh` also accepted, decimals exact). When the code shows a tolerance letter, append it as its own word (`answer 100nF K`); a right value with a wrong/missing/unneeded letter is a strike. Correct answers score 100 + 50 per round past the first, plus a 50 tolerance bonus; clearing round 8 wins with a 250 bonus. A wrong answer is a strike and the same code is asked again — three strikes lose; malformed answers cost nothing. `hint` reveals the multiplier for 30 points (once per round, score floors at 0). After a win or loss, `next` starts a new run at seed + 1. Decoding (`cap`/`ind`/`example`) is refused mid-run; `reset` abandons the run. The view ends with the button row `[Challenge] [Hint] [Next] [Help] [Reset]`.

## Commands and snapshots

- `cap <code>` — decode a 3-digit capacitor code (with optional uppercase EIA tolerance letter).
- `ind <code>` — decode a 3-digit inductor code (with optional uppercase EIA tolerance letter).
- `challenge [seed]` — start an arcade run (current seed, or the given seed 0–99999).
- `answer <value> [unit] [letter]` — answer the live challenge question (see above for accepted forms).
- `hint` — reveal the live multiplier for 30 points (once per round).
- `next` — after a win or loss, start a new run at seed + 1.
- `example` — load `cap 104K`.
- `reset` — clear the current decoding back to the initial prompt.
- `help` — display usage help and the sample command.

`snapshot` saves `cap <code>` or `ind <code>` in plain text (or an empty string when unset), exactly as before; during/after a challenge run it instead saves the whole run (seed, phase, progress, score, strikes, hint, question, and message) as a `challenge …` string. `restore` replays legacy `cap `/`ind ` snapshots, restores `challenge …` snapshots to the exact run state, and falls back to the initial empty state otherwise.

### Records & Status-Wrapped Snapshots

- **Records (`core/App.roc:50-51`):** `records = |model| Panel.records(panel(model))` delegates to [`Panel.records`](../../packages/id-app-kit/Panel.roc) (`Panel.roc:189-190, 202-227`), emitting JSON with `app_id` (`"capacitor-code"`), `message` (`Str`), `ok` (`Bool`), and `lines` (`List(Str)`), with a `"{}"` fallback if JSON encoding fails.
- **Status-wrapped snapshots (`core/App.roc:17`):** `program = Panel.keep_status(...)` (`Panel.roc:154-200`) appends `\n#status <1|0> <escaped_message>` to `program.snapshot` so `restore` preserves `message` and `ok` whenever the inner snapshot body round-trips cleanly, while continuing to accept legacy snapshots without a `#status` suffix.

## Platforms and manifest

Declared in [`app.toml`](app.toml) (`id = "capacitor-code"`, `name = "Capacitor and Inductor Code Decoder"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/capacitor-code`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/capacitor-code-web.wasm"`
- **Purity & permissions (`app.toml:22-23`):** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `core/App.roc:31-32`)

## Checks

27 `expect`s in `core/App.roc` cover the decoder examples, typed errors, legacy snapshot restore, and the challenge (start, scoring, strikes, hint cost, tolerance letter, win/lose playthroughs, `next`, snapshot round-trip, button row).

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
nix develop ../.. --command roc check core/App.roc
nix develop ../.. --command roc check core/main.roc
nix develop ../.. --command roc test core/main.roc
nix develop ../.. --command roc check program/main.roc
nix develop ../.. --command roc check web/main.roc
nix develop ../.. --command roc check stdio/main.roc
nix develop ../.. --command bash program/build.sh
nix develop ../.. --command bash web/build.sh
nix develop ../.. --command bash stdio/build.sh
python3 -I ../../scripts/roc_app_census.py --check --app capacitor-code
```

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (845 lines, 27 col-0 `expect` checks at `L683-844`, `program` `L17`, `stdio_program` `L24`, `wants = |_model| "{}"` `L31-32`, `records` `L50-51`, `app_id` `L82`), platform entrypoints (`program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`), and standalone build scripts, re-verified on `2027-01-01T21:04:57Z` (`2027-01-01T15:04:57-06:00`, `base_sha` `3b914445f6`, producer `Gemini`, seed `Gemini|2027-01-01T21:04:57Z`; 0 manifest/source drift):

| Field                                       | Declared value                                                                                                                   | Verified source                                                                                                          |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `[app].id` / `name` / `version`             | `capacitor-code` / `Capacitor and Inductor Code Decoder` / `0.1.0`                                                               | `app.toml:2-4`, `core/App.roc:81-82` (`title`, `app_id`)                                                                 |
| `[app].description`                         | Decode three-digit capacitor codes, EIA tolerance letters and printed inductor codes into capacitance and inductance with units. | `app.toml:5`                                                                                                             |
| `[app].primary_genre` / `genres`            | `calculator` / `["calculator", "everyday-tool"]`                                                                                 | `app.toml:6-7`                                                                                                           |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                                         | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`capacitor-code.wasm`) |
| `[interfaces.web].mode` / `route`           | `adapter` / `/capacitor-code`                                                                                                    | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                         |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`                        | `app.toml:18` (8 platforms)                                                                                              |
| `[platforms].default_surface` / `line_mode` | `semantic` / `true`                                                                                                              | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc), [`stdio/build.sh`](stdio/build.sh) (`capacitor-code-stdio`)        |
| `[platforms].wasm_bundle`                   | `web/capacitor-code-web.wasm`                                                                                                    | `app.toml:21`, [`web/build.sh`](web/build.sh) (`--output=capacitor-code-web.wasm`)                                       |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                                    | `app.toml:22-23`, `wants = \|_model\| "{}"` at `core/App.roc:31-32` (`27` inline `expect` checks)                        |

## Host ABI & Platform Contracts

- **[`program/main.roc`](program/main.roc) (`roc-world`):** Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = App.program` ([`core/App.roc`](core/App.roc) `core/App.roc:7-17`), targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`, including `plaza_abi_version() -> 1` and paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md). `wants = |_model| "{}"` at `core/App.roc:31-32` (per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)) matches [`app.toml`](app.toml) (`app.toml:22-23`, `purity = "pure"`, `permissions = []`). Built by standalone `program/build.sh` to `program/capacitor-code.wasm`.
- **[`web/main.roc`](web/main.roc) (`roc-web-wasm`):** Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = App.program` (`core/App.roc:7-17`), targeting the Web Wasm ABI v1 (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md). Built by standalone `web/build.sh` to `web/capacitor-code-web.wasm`, matching `app.toml` `wasm_bundle`.
- **[`stdio/main.roc`](stdio/main.roc) (`roc-stdio`):** Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) with `program = App.stdio_program` (`core/App.roc:19-28`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)). The `roc-stdio` platform supports both `x64musl` and `arm64musl` native targets (`pkgs/id/examples/roc-stdio/platform.roc:1,15`); standalone `stdio/build.sh` builds `--target=x64musl` to `stdio/capacitor-code-stdio`.
- **Semantic-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "semantic"` and `line_mode = true`.
- **Repo-root verification commands (`27` inline `expect` checks in `core/App.roc`):**
  - `nix develop ./pkgs/id --command roc check pkgs/id/apps/capacitor-code/core/App.roc`
  - `nix develop ./pkgs/id --command roc check pkgs/id/apps/capacitor-code/core/main.roc`
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/capacitor-code/core/main.roc`
  - `nix develop ./pkgs/id --command roc check pkgs/id/apps/capacitor-code/program/main.roc`
  - `nix develop ./pkgs/id --command roc check pkgs/id/apps/capacitor-code/web/main.roc`
  - `nix develop ./pkgs/id --command roc check pkgs/id/apps/capacitor-code/stdio/main.roc`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/capacitor-code/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/capacitor-code/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/capacitor-code/stdio/build.sh`
  - `nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app capacitor-code`

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) + `workflow_dispatch`.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
