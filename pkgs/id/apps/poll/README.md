# Poll (`poll`)

A standalone poll, from the everyday utility gap suite (#21554). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

Each participant has at most one ballot, and voting again replaces it. Three counting methods are built in:

- **plurality:** one option per ballot; the most votes wins
- **approval:** a ballot names every option its voter accepts; the most approvals wins
- **ranked:** a ballot ranks options in order of preference, counted by instant runoff

Ranked counting goes in rounds. Each round counts every ballot for its highest-ranked option still in the race. An option with more than half of the ballots still counting wins. Otherwise every option tied for the fewest votes is eliminated together, so there is no arbitrary tie-break, and if all remaining options are tied the result is a tie. A ballot whose ranked options are all eliminated stops counting.

## Commands

The same line protocol works on every surface:

- `ask <question>`: set the question
- `option <text>`: add an option (at most 12, each at most 80 bytes)
- `drop <n>`: remove option `n`
- `method plurality`, `method approval` or `method ranked`
- `vote <n ...>`: cast or replace your ballot, for example `vote 2`, `vote 1,3` or `vote 3>1>2`
- `unvote`: withdraw your ballot
- `close` and `reopen`: stop or resume voting
- `reset`: clear the ballots and reopen voting, keeping the question, options, method and owner
- `challenge`: start the arcade challenge (below)
- `answer <n>`: guess the current challenge count (a bare number also works while a round is active)
- `hint`: buy a hint for the current challenge round
- `next`: bank a finished challenge set and start a harder one
- `help`: list the commands

The first participant to configure the poll owns it. Only the owner can change the setup, close, reopen or reset, and the setup is locked once the first ballot is cast so no ballot can come to mean something else. The shared records hold the counts but not who voted for what.

## Arcade challenge

`challenge` starts 5 escalating rounds of questions about a built-in poll described in each prompt — its method, options and every ballot, numbered from 1 as in the poll view; the seed rotates which question set a round draws from. The answers are computed from those ballots with the same plurality, approval and instant-runoff counting as the poll itself. Each round allows 3 tries: a correct answer scores 100, 60 or 30 points by try, plus a streak bonus of 10 points per consecutive correct round already in the streak. `hint` costs 25 points (once per round) and gives a range and a first step. Reaching the set goal by the end of round 5 wins (`WIN`, otherwise `LOSE`), with a final `Grade: S/A/B/C/D` line; the goal is 300 in set 1 and rises by 50 per set up to 500, so later sets stay harder even once the question sets cycle. The last try, a short final round and a goal that is out of reach raise a `DANGER` warning, and reaching the goal early is flagged as secured. `next` banks a finished set's score and starts a harder set; `challenge` refuses to restart a set in play (no refunding hints or bad rounds) and, after a set finishes, retries that set keeping the banked total. Every view carries a state-aware `Buttons: [...]` row whose labels are verbatim commands — `[Answer <n>]` buttons cover every reachable count while a round is active, and vote/method/close/reopen/reset buttons show for the poll — so the whole loop is playable by buttons alone, alongside a goal/score/banked/round/tries/streak HUD in both the semantic view and stdio. Challenge state is presenter state only — it casts no ballot and leaves the poll untouched — and snapshots for a seed-0 poll with no challenge started are byte-identical to the legacy form, with additive `seed`/`challenge_*` keys riding along after that; restored challenge state is checked against what play can actually reach, so a forged snapshot cannot bank unearned points.

## Manifest contract (`app.toml`)

- **App:** `id = "poll"`, `name = "Poll"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/poll"`
- **Platforms:** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/poll-web.wasm"`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants` returns `"{}"`)

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) ([`#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol)), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) (host [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc` ([`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)) and `web/main.roc` ([`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)) expose `App.program` (`core/App.roc:93-103`); `stdio/main.roc` ([`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)) exposes `App.stdio_program` (`core/App.roc:105-114`).
- **Capability declarations:** `app.toml:22-23` declares `purity = "pure"` and `permissions = []`, matching `core/App.roc:863-864` (`wants = |_model| "{}"`).
- **Build outputs:** `program/build.sh` emits `program/poll.wasm`, `web/build.sh` emits `web/poll-web.wasm` (checked via `wasm_size_budget poll poll-web.wasm`), and `stdio/build.sh` emits `stdio/poll-stdio`.

## Build and test

From the repository root inside the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/poll/core/main.roc  # 54 inline expects in core/App.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/poll/program/build.sh   # roc-world module for id serve
nix develop ./pkgs/id --command bash pkgs/id/apps/poll/web/build.sh       # standalone roc-web-wasm module
nix develop ./pkgs/id --command bash pkgs/id/apps/poll/stdio/build.sh     # native roc-stdio binary
printf 'ask Lunch?\noption Tacos\noption Soup\nvote 1\n' | ./pkgs/id/apps/poll/stdio/poll-stdio
```

Build outputs are gitignored.
