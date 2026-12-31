# Crest Tricks

Two heralds play eight tricks with the jacks, queens, kings and aces of all four suits. You lead the first trick. The view ends with a state-aware button row naming only the commands that are legal right now — `Buttons: [Left] [Right] [Play] [Hint] [Concede] [Reset] [Help]` during a match (dropping `[Hint]` once hints are spent and `[Reset]` once the reset cap is hit) and `Buttons: [Next] [Reset] [Help]` after it — and the parser accepts those exact labels, so the default-controls deck, the text box and the terminal all send the same commands. Case and word aliases work too: `a`/`A`/`left` and `d`/`D`/`right` (also `<`/`>`) move the cursor, `x`/`X`/`play`/`p`/`enter` plays the selected card, `h`/`hint` asks for a hint, `c`/`concede`/`forfeit` concedes the match, `?`/`help` shows the command summary, `n`/`next`/`rematch` starts the next deal after a match, and `r`/`reset`/`restart` replays the current deal at the current level. Typing a card face such as `AH` or `ah` selects that card directly. Anything else — an unknown command, a card you do not hold, an illegal reply, `[Next]` before the match ends, a spent hint or reset, or play inputs after it ends — is rejected with a loud `ERROR:` notice in the view and changes nothing else. There is no undo.

Hearts H are always trump. D, C and S mean diamonds, clubs and spades. When replying, follow the lead's suit if you hold it; otherwise any card is allowed. A higher card of the same suit wins, and a heart beats any other suit. The trick winner leads next. At level 0 you need five of the eight tricks to win the match and four is a draw. Winning a match and taking `[Next]` escalates to the next deal at level 1 or higher: the target rises to six tricks (five is a draw), the rival stops spending trump on jack and queen leads, and a match win pays a bonus of 25 points per level. `[Next]` after a draw keeps the level and after a loss eases one level (floor 0); levels cap at 9. `[Reset]` replays the same deal at the same level, at most twice per deal, and a reset after any trick or hint costs 15 points of debt. `[Concede]` ends the match as a loss immediately for 10 points of debt. Debt (capped at 180) is subtracted from gross points to give the net `SCORE`; gross points repay it once, and only the uncovered remainder carries into the next deal, so concede-cycling through seeds or memorise-and-replay resets do not pay.

Each trick you take scores `10 + 5 × current streak` points before the streak increments. The view shows a `GOAL` line (tricks still needed, and how many the CPU needs to stop you), a `DANGER` line when you must win every remaining trick, when the target is already out of reach, or when the CPU has led trump, a `SCORE` line (net points, gross points, debt, hints and resets used), a `GRADE` (`-` until the match ends), and the CPU's remaining card and heart counts (deducible from the known 16-card pack). A hint (three per match, 10 points of debt each) tries every legal card, rolls the rest of the match out under a fixed policy — lead the dearest card, reply with the cheapest winner or shed the cheapest legal card — and selects the card with the best simulated finish, cheapest on ties; the simulated scoreline is never shown, so the hint does not leak the rival's hidden cards. At the end of a match you get a grade: S for a won 8 tricks with no hints, resets or debt, A for a win with 7 or more, B for a win, C for a draw, D for a loss with at least 3 tricks, otherwise F.

The solo rival replies with its cheapest winning legal card, or sheds its cheapest legal card when it cannot win; from level 1 it sheds a plain card instead of trumping a jack or queen lead. It leads its highest non-trump card, or its cheapest trump when it holds only hearts. The table shows both cards from the previous trick beside the current lead. A blank lead means you open the trick.

The low six seed bits select the teaching deal or a shuffled pack, but fresh deals are winnable-generated: exhaustive search against the fixed rival policy shows 26 of the 64 raw deals cannot reach five tricks at level 0 even under optimal play (42 of 64 cannot reach six at level 1+), so `init` and `[Next]` remap the seed forward to the next deal whose optimal finish reaches the target for that level (38 such seeds at level 0, 23 at level 1+). Every fresh deal is therefore winnable in principle, though the hint policy does not guarantee finding the line. In seed zero the tape `xddxxddxdddxxxx` wins 6 to 2 for 95 points (grade B); seed 3 with `xdxddxxxxxx` loses 3 to 5 for 35 points (grade D).

## State, Records, and Snapshots

- **Snapshots:** `snapshot` emits a versioned C4 string: `C4<seed><pos><choice><level><hints><points:2><debt:2><resets><notice-length><journal><notice>` (`choice` 1 marks a concession), using base64url symbols (`A-Z`, `a-z`, `0-9`, `-`, `_`) for the header fields, 3-byte journal entries (`x<pos>A`) for up to eight played tricks, and the current notice encoded as two symbols per byte (notices are at most 63 bytes). `restore` bounds every header field (seed < 64, cursor < 8, level ≤ 9, hints ≤ 3, points ≤ 445, debt ≤ 180, resets ≤ 2, journal ≤ 24 bytes), replays the journal on the raw saved deal at the saved level, requires the saved gross points to equal exactly what the journal earned and the debt to cover any hints taken, and falls back to `init(0)` unless `snapshot(candidate) == text`. Legacy C3 snapshots (`C3<seed><pos><choice><level><hints><points:2><notice-length><journal><notice>`) and C2 snapshots (`C2<seed><pos><choice><journal>`, length `5..=29` with `len % 3 == 2`) still restore exactly as before — on their raw deal, even one fresh generation would now skip — at zero debt and resets (C2 also at level 0 with no hints or notice).
- **Records & Wants:** `records` emits JSON with `turn`, `score` (net points), `gross`, `debt`, `resets`, `tricks`, `rival`, `level`, `hints`, and `app_result` (`app_id: "crest-tricks"`, `result_kind: "match"`, `players: ["herald","cpu"]`, `score` net, `outcome` in `"in_progress" | "won" | "lost" | "draw"`, `grade` in `"S" | "A" | "B" | "C" | "D" | "F" | "-"`, `summary`). `wants` returns `{}`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "crest-tricks"`, `name = "Crest Tricks"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/crest-tricks"`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/crest-tricks-web.wasm"`, `purity = "pure"`, `permissions = []`), `crest-tricks` supports all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) and includes 32 inline `expect` tests in `game/Game.roc`:

| Platform       | Entrypoint         | Build script            | Output                      |
| -------------- | ------------------ | ----------------------- | --------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/crest-tricks.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/crest-tricks-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/crest-tricks-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text table view. Run unit tests with:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/crest-tricks/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/crest-tricks/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/crest-tricks/game/main.roc
python3 pkgs/id/scripts/roc_app_census.py
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```

## Host ABI & Platform Contracts

`crest-tricks` targets the host ABIs defined in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), and the native `x64musl` 3-callback `roc-stdio` host ([`roc-stdio/README.md`](../../examples/roc-stdio/README.md), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) across three thin Roc entrypoints backed by [`game/Game.roc`](game/Game.roc):

| Target         | Entrypoint                             | Platform                                                                               | Program Export                                                                              |
| -------------- | -------------------------------------- | -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| `roc-world`    | [`program/main.roc`](program/main.roc) | [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)       | `Game.program` (`game/Game.roc:14-24`)                                                      |
| `roc-web-wasm` | [`web/main.roc`](web/main.roc)         | [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) | `Game.program` (`game/Game.roc:14-24`)                                                      |
| `roc-stdio`    | [`stdio/main.roc`](stdio/main.roc)     | [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)       | `Inspect.stdio(Game.program)` ([`id-midway-kit`](../../packages/id-midway-kit/package.roc)) |

- **Manifest & runtime parity:** [`app.toml`](app.toml) (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/crest-tricks-web.wasm"`, lines 22–23: `purity = "pure"`, `permissions = []`) matches `game/Game.roc:476-477` (`wants = |_m| "{}"` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol); `Game.program` at `game/Game.roc:14-24`, 32 inline `expect` checks), with zero runtime ABI drift.

### Manifest (`app.toml`) Audit

| Field | Declared in `app.toml` | Source & Contract Verification |
| --- | --- | --- |
| `app.id` / `name` / `version` | `crest-tricks` / `Crest Tricks` / `0.1.0` | Matches `app_id` in `records()` ([`game/Game.roc`](game/Game.roc) `L470`; `32` inline `expect` checks) |
| `app.primary_genre` / `genres` | `card` / `["card", "tabletop"]` | Matches card catalog metadata in [`app.toml`](app.toml) (`app.toml:6-7`) |
| `program.kind` / `source` | `roc-world` / `program/` | [`program/main.roc`](program/main.roc) (`L10`) exposes `Game.program` (`game/Game.roc:14-24`) |
| `interfaces.web` | `mode = "adapter"`, `route = "/crest-tricks"` | [`web/main.roc`](web/main.roc) (`L10`) exposes `Game.program`; builds `web/crest-tricks-web.wasm` |
| `platforms.supported` | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | [`stdio/main.roc`](stdio/main.roc) (`L12`) wraps `Inspect.stdio(Game.program)`; build wrappers delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh) |
| `platforms.default_surface` / `line_mode` | `text` / `true` | Text-first line-oriented command interface in `game/Game.roc` |
| `platforms.purity` / `permissions` | `pure` / `[]` (`app.toml:22-23`) | Matches `wants = \|_m\| "{}"` in [`game/Game.roc`](game/Game.roc) (`L476-477`) |

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `crest-tricks` Roc Plaza card app (`pkgs/id/apps/crest-tricks`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (manifest census via [`roc_app_census.py`](../../scripts/roc_app_census.py); patch-series handoff follows the [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)
