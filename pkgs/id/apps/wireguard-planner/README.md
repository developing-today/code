# WireGuard Peer & AllowedIPs Planner

Plan a small WireGuard tunnel before you write any config. Set the tunnel
subnet, add peers, give each one its AllowedIPs, and the planner shows which
networks overlap and which peer WireGuard will send that traffic to.

```text
subnet 10.6.0.0/24
peer laptop 10.6.0.2
allow laptop 10.6.0.0/24
peer phone
allow phone 10.6.0.0/25
```

This interface takes the subnet's first address. A peer added without an
address gets the next free one. Each peer starts with its own address as a
`/32`. Changing the subnet is refused while a peer would fall outside it
or land on its network, interface or broadcast address.

| Command                          | What it does                                                                    |
| -------------------------------- | ------------------------------------------------------------------------------- |
| `subnet <cidr>`                  | Sets the tunnel network, from `/8` to `/30`.                                    |
| `peer <name> [address]`          | Adds a peer at that address or the next free one                                |
| `allow <name> <cidr,cidr…>`      | Replaces the peer's AllowedIPs.                                                 |
| `endpoint <name> <host:port>`    | Sets where the peer is reached, or `none`.                                      |
| `keepalive <name> <secs \| off>` | Sets PersistentKeepalive.                                                       |
| `remove <name>`                  | Removes a peer.                                                                 |
| `listen <port>`                  | Sets this interface's UDP ListenPort.                                           |
| `config` / `summary`             | Switches between the config and the plan.                                       |
| `example`                        | Loads the worked example (idle only).                                           |
| `help` / `reset`                 | Shows help; reset clears an idle plan, or restarts a campaign keeping the plan. |

Commands are single-line and capped at 512 UTF-8 bytes (`core/App.roc`).

## Overlaps

WireGuard routes by the longest matching prefix, and an exact prefix belongs
to one peer only. So when one peer's AllowedIPs sit inside another's, the
planner names the peer that wins; when two peers list the same network, it
says the later peer keeps it. It also flags a peer whose AllowedIPs leave out
its own tunnel address.

## Keys

The planner never makes or stores keys. The config shows `<…>` placeholders;
make each key on its own device with `wg genkey` and `wg pubkey`. IPv4 only.

## Arcade challenge

Type `play` (or tap **play**) to start an 8-job campaign over the same
arithmetic the planner uses — peer addresses, network sizes, usable
hosts, the next free address, AllowedIPs prefix routing, and the
default ListenPort. Each job has four variants (the prefixes, counts
and peer layout change), mixed from the seed and a campaign cycle
that quitting, finishing or restarting advances — so cycling `reset`
or `quit` a few times cannot bring back the same run to replay
memorised answers or refund hints. Answers are exact — too low leaves
an address uncounted, too high invents one — and a finished campaign
earns a grade from S to F: a win always grades at least D, and a loss
at most D, however many points were banked.

- Answer with `answer <n>` (aliases `guess`, `submit`), a bare number,
  or `+` / `-` (arrows and `wasd` work too) to move your pick by the
  current step, then `answer` (aliases `enter`, `go`) to commit it.
  `step` cycles the move size through 1, 10, 100, 1000 and 10000, so
  even five-digit answers are reachable by buttons alone. Picks run
  from 1 to 99999. Commands are case-insensitive; extra words are
  refused with a `NOTICE:` and never spend a try.
- Each job allows 3 tries (2 on jobs 7–8) and the campaign 3 lives;
  running out of tries costs a life and retries the job, with a
  `DANGER` warning on the last try or last life. The exact answer
  stays hidden on a retry. A miss costs 10 points and breaks the
  streak.
- `hint` (alias `clue`) gives up to 3 staged hints per job, costing
  15, then 30, then 45 points off that job's award; hints stay spent
  across a lost life, and a fourth hint is refused. A correct answer
  scores `50 + 25×level + 25×(tries left − 1) + 10×streak − hint
costs`, so later jobs are worth more.
- `undo` restores only an uncommitted pick/step — answers, hints and
  finished campaigns are settled and cannot be refunded or revived.
  `score` reports the campaign, `quit` (alias `stop`) leaves it, and
  `next` (aliases `play`, `start`, `begin`, `again`) starts the next
  rotation after a win or loss. `reset` during or after a campaign
  restarts it in a new rotation and keeps your plan.
- The `Buttons:` row is state-aware — only live commands for the
  current state are listed, and every bracketed token typed verbatim
  works on the button deck, in the text box and in the terminal.
- The planner, the worked example and planner help are paused mid-job
  so none of them can answer for you; quit first. A planner command
  that succeeds after a win or loss clears the campaign into the next
  rotation, while a failed or malformed one changes nothing but the
  message — junk cannot wipe a finished grade. A campaign rides along
  in snapshots as a trailing `game …` line, with an additive
  `wg2 <seed> <step> <prev-step>` line for the rotation and an
  additive `wg3 <cycle>` line for the campaign cycle; legacy
  snapshots without either line restore unchanged (cycle 0, original
  jobs), and idle snapshots at the defaults are byte-identical to
  legacy ones. Restored campaigns and plans are validated against
  the game's own invariants, so a forged snapshot cannot claim a win
  whose final pick never landed, a loss on the exact answer, or a
  grade, score or plan the game never awards.

## Platforms, build, and test

Per `app.toml` (`id = "wireguard-planner"`, `name = "WireGuard Peer & AllowedIPs Planner"`,
`version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`,
`[program] kind = "roc-world"`, `source = "program/"`), this pure, permission-free app
(`purity = "pure"`, `permissions = []`, `default_surface = "semantic"`,
`line_mode = true`, `wasm_bundle = "web/wireguard-planner-web.wasm"`, `[interfaces.web]`
`mode = "adapter"`, `route = "/wireguard-planner"`) targets `roc-world`, `roc-web-wasm`,
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh` from the shared `core/App.roc` package (`wants = |_model| "{}"` at `core/App.roc:54`). From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/wireguard-planner/core/main.roc        # 40 in-source expect checks
nix develop ./pkgs/id --command bash pkgs/id/apps/wireguard-planner/program/build.sh         # builds program/wireguard-planner.wasm (roc-world)
nix develop ./pkgs/id --command bash pkgs/id/apps/wireguard-planner/web/build.sh             # builds web/wireguard-planner-web.wasm (roc-web-wasm)
nix develop ./pkgs/id --command bash pkgs/id/apps/wireguard-planner/stdio/build.sh           # builds stdio/wireguard-planner-stdio (roc-stdio)
nix develop ./pkgs/id --command node pkgs/id/apps/wireguard-planner/test-web.mjs             # Node.js differential oracle against web/wireguard-planner-web.wasm
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`core/App.roc:53-54`)**: returns `wants = |_model| "{}"`
  per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching
  [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`, 40 inline `expect` checks).

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T16:14:50Z` / `2027-01-01T10:14:50-06:00` (base `a3293598e282ba9dd13809d6f7d022fb8618bfd9`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T16:14:50Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                 | Verified source alignment                                                                                                                                                                            |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "wireguard-planner"`, `name = "WireGuard Peer & AllowedIPs Planner"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]` | Matches `records` (`core/App.roc:98-99`) and directory `pkgs/id/apps/wireguard-planner/`.                                                                                                            |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                 | `program/main.roc:10` binds `App.program` (`core/App.roc:9-19`); `program/build.sh` emits `wireguard-planner.wasm`.                                                                                  |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/wireguard-planner"`                                                                                                                          | `web/main.roc:10` binds `App.program` with `wasm_bundle = "web/wireguard-planner-web.wasm"`; `web/build.sh` checks `wasm_size_budget`.                                                               |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "semantic"`; `line_mode = true`               | `stdio/main.roc:10` binds `App.stdio_program` (`core/App.roc:21-26`); `stdio/build.sh` emits `wireguard-planner-stdio`. `core/App.roc` has 1,670 lines and 40 inline `expect` checks (`L1392-1661`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                       | `wants =                                                                                                                                                                                             | _model | "{}"` (`core/App.roc:53-54`) matches zero runtime capability requests. |
