# Subnet Calculator

Work out IPv4 networks, masks and host counts, split and combine CIDR blocks, and expand, compress and size IPv6 prefixes. Every result uses exact integer arithmetic, and the app makes no network requests.

Enter one command at a time. The same commands work on the web, stdio and program hosts, and `example`, `help` and `reset` work everywhere.

- `192.168.1.0/26` (or `cidr 192.168.1.0/26`): network, netmask, wildcard mask, broadcast, usable host range and total addresses. A bare address is a /32, and an address with host bits set is placed in its network.
- `split 192.168.1.0/24 26`: the /26 subnets of a /24, up to 65,536 subnets with the first 16 listed.
- `aggregate 10.0.0.0/24 10.0.1.0/24`: the fewest CIDR blocks that cover up to 16 networks exactly.
- `range 10.0.0.1 10.0.0.9`: the fewest CIDR blocks that cover an address range exactly.
- `mask 255.255.255.192` or `mask /26`: convert between a netmask and a prefix length.
- `hosts 500`: the smallest block with that many usable hosts.
- `2001:db8::1/64` (or `ipv6 2001:db8::1/64`): the RFC 5952 compressed form, the full expanded form, and for a prefix its network, first and last addresses, address count and number of /64 subnets.
- `challenge`: a 6-round CIDR quiz (usable hosts, block sizes, splits, host-count sizing, aggregation, ranges, IPv6 subnet counts) with 3 lives and streak scoring. Answer with `answer <n>` or a bare number; `hint` costs 25 once per round, `undo` takes back one move, `next` after a win starts a harder set (after a loss it retries the level), and `quit`/`off` (or `challenge off`) leaves. The calculator is paused during a game; idle `next` still cycles the worked-example tour.

Worked example: 192.168.1.0/26 has netmask 255.255.255.192, wildcard mask 0.0.0.63, broadcast 192.168.1.63 and 62 usable hosts from 192.168.1.1 to 192.168.1.62. A /24 splits into four /26 subnets.

A /31 has two usable addresses and no broadcast, as RFC 3021 allows on point-to-point links, and a /32 is a single host. IPv6 addresses with embedded IPv4 notation or a zone index are rejected with a message. A rejected command keeps the last result.

## Persistence & Hosts

`pin` and `unpin` toggle `persistence_hint` between `auto_saved` and `pinned_permanent` (starting at `ephemeral` on an untouched workspace). Snapshots use `id.workspace/v1` JSON (with legacy command-string restore migration) and bounded `RocJson.decode_bounded(raw, 65536)` validation failing closed to the initial state on corrupt, wrong-schema, wrong-`app_id`, or oversized payloads. `records` emits `workspace_schema`, `persistence_hint`, `workspace_export`, `graph_proposal` (`Graph.plan_with_limits` 64 ops / 65,536 bytes), and a byte-exact `id.backup/v2` BLAKE3 manifest (`developing-today/id/node-backup-manifest/v2\0`). Supports all 8 platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/subnet-cidr/app.toml` (`id = "subnet-cidr"`, `name = "Subnet Calculator"`, `version = "0.1.0"`, `route = "/subnet-cidr"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/subnet-cidr-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (52 `expect` checks via `roc test pkgs/id/apps/subnet-cidr/core/main.roc`)

## Arcade pass (2026-12-24, lane TE)

`next` cycles a seven-step worked-example tour (network, split, hosts,
mask, range, aggregate, IPv6) in teaching order, storing the canonical
example command so snapshots restore exactly. The view declares
`[Example] [Next] [Help] [Reset] [Pin]` buttons.

## Arcade pass (2026-12-24, lane UY)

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
