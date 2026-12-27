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
- `reset`: start a new, empty poll
- `help`: list the commands

The first participant to configure the poll owns it. Only the owner can change the setup, close, reopen or reset, and the setup is locked once the first ballot is cast so no ballot can come to mean something else. The shared records hold the counts but not who voted for what.

## Manifest contract (`app.toml`)

- **App:** `id = "poll"`, `name = "Poll"`, `version = "0.1.0"`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/poll"`
- **Platforms:** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/poll-web.wasm"`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants` returns `"{}"`)

## Build and test

```sh
roc test core/main.roc  # 40 inline expects in core/App.roc
bash program/build.sh   # roc-world module for id serve
bash web/build.sh       # standalone roc-web-wasm module
bash stdio/build.sh     # native roc-stdio binary
printf 'ask Lunch?\noption Tacos\noption Soup\nvote 1\n' | ./stdio/poll-stdio
```

Build outputs are gitignored.
