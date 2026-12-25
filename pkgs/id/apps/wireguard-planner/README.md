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
`/32`.

| Command                          | What it does                                     |
| -------------------------------- | ------------------------------------------------ |
| `subnet <cidr>`                  | Sets the tunnel network, from `/8` to `/30`.     |
| `peer <name> [address]`          | Adds a peer at that address or the next free one |
| `allow <name> <cidr,cidr…>`      | Replaces the peer's AllowedIPs.                  |
| `endpoint <name> <host:port>`    | Sets where the peer is reached, or `none`.       |
| `keepalive <name> <secs \| off>` | Sets PersistentKeepalive.                        |
| `remove <name>`                  | Removes a peer.                                  |
| `listen <port>`                  | Sets this interface's UDP ListenPort.            |
| `config` / `summary`             | Switches between the config and the plan.        |
| `example`                        | Loads the worked subnet and two-peer example.    |
| `help` / `reset`                 | Shows command help or resets to an empty plan.   |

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

Type `play` (or tap **Play**) to start an 8-job campaign over the same
arithmetic the planner uses: peer addresses in a `/24`, total addresses in a
`/25`, usable hosts in a `/30`, the next free peer address, the winning
AllowedIPs prefix, usable hosts in a `/28`, the default ListenPort, and
usable hosts in a `/16`. Answers are exact — too low leaves an address
uncounted, too high invents one.

- Answer with `answer <n>` (aliases `guess`, `submit`), a bare number, or
  `+` / `-` (arrows and `wasd` work too) to set your pick, then `answer`
  (aliases `enter`, `go`) to commit it. Picks run from 1 to 99999.
- Each job allows 3 tries and the campaign 3 lives; three misses cost a life
  and retry the job, with a `DANGER` warning on the last try or last life.
  A miss costs 10 points.
- `hint` (alias `clue`) gives up to 3 staged hints per job; each takes 15
  points off that job's award. A correct answer scores
  `50 + 25×level + 25×(tries left − 1) + 10×streak − 15×hints`, so a clean
  run through all 8 jobs scores 1980.
- `undo` takes back one move, `score` reports the campaign, `quit` (alias
  `stop`) leaves it, and `next` (aliases `play`, `start`, `begin`, `again`)
  restarts after a win or loss. The button row —
  `[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]` — drives the
  same commands.
- The planner is paused mid-job so a stale plan can't answer for you; quit
  first. Using the planner after a win or loss clears the campaign. A
  running or finished campaign rides along in snapshots as a trailing
  `game …` line; idle snapshots are unchanged.

## Platforms, build, and test

Per `app.toml` (`id = "wireguard-planner"`, `version = "0.1.0"`, `[program]
kind = "roc-world"`, `source = "program/"`), this pure, permission-free app
(`purity = "pure"`, `permissions = []`, `default_surface = "semantic"`,
`line_mode = true`, `wasm_bundle = "web/wireguard-planner-web.wasm"`, web
adapter route `/wireguard-planner`) targets `roc-world`, `roc-web-wasm`,
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh` from the shared `core/App.roc` package (`wants = |_model| "{}"`):

```sh
roc test core/main.roc        # 33 in-source expect checks
bash program/build.sh         # builds program/wireguard-planner.wasm (roc-world)
bash web/build.sh             # builds web/wireguard-planner-web.wasm (roc-web-wasm)
bash stdio/build.sh           # builds stdio/wireguard-planner-stdio (roc-stdio)
node test-web.mjs             # Node.js differential oracle against web/wireguard-planner-web.wasm
```
