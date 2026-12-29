# Subnet Calculator

Work out IPv4 networks, masks and host counts, split and combine CIDR blocks, and expand, compress and size IPv6 prefixes. Every result uses exact integer arithmetic, and the app makes no network requests.

Enter one command at a time. The same commands work on the web, stdio and program hosts, and `example`, `help` and `reset` work everywhere (help is masked and the example locked during a challenge; reset keeps seed, pin, run counter and debt). Every view ends with a state-aware `Buttons: [...]` row whose labels are the exact typed commands.

- `192.168.1.0/26` (or `cidr 192.168.1.0/26`): network, netmask, wildcard mask, broadcast, usable host range and total addresses. A bare address is a /32, and an address with host bits set is placed in its network.
- `split 192.168.1.0/24 26`: the /26 subnets of a /24, up to 65,536 subnets with the first 16 listed.
- `aggregate 10.0.0.0/24 10.0.1.0/24`: the fewest CIDR blocks that cover up to 16 networks exactly.
- `range 10.0.0.1 10.0.0.9`: the fewest CIDR blocks that cover an address range exactly.
- `mask 255.255.255.192` or `mask /26`: convert between a netmask and a prefix length.
- `hosts 500`: the smallest block with that many usable hosts.
- `2001:db8::1/64` (or `ipv6 2001:db8::1/64`): the RFC 5952 compressed form, the full expanded form, and for a prefix its network, first and last addresses, address count and number of /64 subnets.
- `challenge`: a 6-round CIDR quiz (usable hosts, block sizes, splits, host-count sizing, aggregation, ranges, IPv6 subnet counts) with 3 lives, streak scoring and an S-F grade. Questions are generated from the app seed and a run counter, so every start, retry and `next` deals fresh questions at escalating ranges/goals (level capped at 9). Tap one of the four declared `answer <n>` buttons, or type `answer <n>` / a bare number (commas and a leading `/` are accepted); `hint` costs 25 once per round and any shortfall becomes debt that later gains pay first. Answers, hints and misses are final (no undo): quitting, `reset` or retrying carries unpaid hint debt plus 25 per miss (capped at 300) into the next run, and winning clears it. `next`/`again` after a win starts a harder set, after a loss it retries the level with fresh questions, and `quit`/`off` (or `challenge off`) leaves. The calculator, example and worked help are locked during a game; idle `next` still cycles the worked-example tour. Commands are case-insensitive and aliases (`quiz`, `clue`, `ans`, `q`, `combine`, …) canonicalise to the button verb.

Worked example: 192.168.1.0/26 has netmask 255.255.255.192, wildcard mask 0.0.0.63, broadcast 192.168.1.63 and 62 usable hosts from 192.168.1.1 to 192.168.1.62. A /24 splits into four /26 subnets.

A /31 has two usable addresses and no broadcast, as RFC 3021 allows on point-to-point links, and a /32 is a single host. IPv6 addresses with embedded IPv4 notation or a zone index are rejected with a message. A rejected command keeps the last result.

## Persistence & Hosts

`pin` and `unpin` toggle `persistence_hint` between `auto_saved` and `pinned_permanent` (starting at `ephemeral` on an untouched workspace). Snapshots use `id.workspace/v1` JSON (with legacy command-string restore migration) and bounded `RocJson.decode_bounded(raw, 65536)` validation failing closed to the initial state on corrupt, wrong-schema, wrong-`app_id`, or oversized payloads. `records` emits `workspace_schema`, `persistence_hint`, `workspace_export`, `graph_proposal` (`Graph.plan_with_limits` 64 ops / 65,536 bytes), and a byte-exact `id.backup/v2` BLAKE3 manifest (`developing-today/id/node-backup-manifest/v2\0`). Supports all 8 platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/subnet-cidr/app.toml` (`id = "subnet-cidr"`, `name = "Subnet Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`)
- **Program & web interface:** `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/subnet-cidr"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/subnet-cidr-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (56 `expect` checks via `roc test pkgs/id/apps/subnet-cidr/core/main.roc`)

## Arcade pass (2026-12-24, lane TE)

`next` cycles a seven-step worked-example tour (network, split, hosts,
mask, range, aggregate, IPv6) in teaching order, storing the canonical
example command so snapshots restore exactly. The view declares
`[Example] [Next] [Help] [Reset] [Pin]` buttons.

## Arcade pass (2026-12-24, lane UY; superseded in part by lane YS below)

`challenge` adds the house-standard game: 6 escalating rounds over the
app's own CIDR maths across three harder level sets, 3 lives (`DANGER
last life!` on the last), streak scoring (a correct answer scores
100 + (round - 1) * 25 + streak * 25, so a perfect run is 1350 against
goals of 700/800/900), `hint` at -25 once per round, one-step `undo`,
win/lose with an S/A/B/C/D/F grade, `next` for a harder set after a win
(retry after a loss), and `quit`/`off`. The HUD shows level, round,
lives, score, streak and goal, and the view declares
`[Example] [Next] [Help] [Reset] [Pin] [Challenge] [Hint] [Undo] [Quit]`.
Game state rides in the snapshot only while a game is present, so idle
snapshots are byte-identical to the pre-game format and legacy
command-string restore is unchanged.

## Arcade pass (2026-12-24, lane YS, second pass)

Seeded question generation (seed + run counter) replaces the fixed
sets, with four answer buttons per round for button-only play; undo is
retired, hint shortfalls become debt, and quit/reset/retry carry
hint/miss debt into fresh questions instead of refunding them. Help,
example and the calculator are locked/masked mid-run, buttons are a
state-aware `Buttons:` row of exact commands, case/aliases
canonicalise, and snapshot decode validates reachable state (counts,
streak, score ceiling/granularity, event value) while legacy v1 games
and command strings still restore. `seed`/`runs`/`debt` snapshot fields
are additive and omitted at their defaults.

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (native `roc-world` host ABI) and [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI).
- **Platform bindings**:
  - `program/main.roc` — binds `App.program` to the `roc-world` platform.
  - `web/main.roc` — binds `App.program` to the `roc-web-wasm` platform (`wasm_bundle = "web/subnet-cidr-web.wasm"`).
  - `stdio/main.roc` — binds `App.stdio_program` to the `roc-stdio` platform.
- **Manifest & capability parity (`app.toml` vs `core/App.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []`.
  - `wants` (`core/App.roc:66-67`) returns `"{}"` unconditionally (`wants = |_model| "{}"`, wrapped via `Panel.keep_status`; verified by `expect wants(init(0)) == "{}"` at line 1489), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.
