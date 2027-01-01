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

- **Manifest:** [`app.toml`](app.toml) (`id = "subnet-cidr"`, `name = "Subnet Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `topics = ["networking", "dev"]`, `tags = ["ipv4", "ipv6", "cidr", "subnets"]`)
- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/subnet-cidr"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/subnet-cidr-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`app.toml:24-25`; `core/App.roc:66-67` defines `wants = |_model| "{}"`; 56 inline `expect` checks in `core/App.roc`)
- **Build & test:** From the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/subnet-cidr/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/subnet-cidr/core/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/subnet-cidr/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/subnet-cidr/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/subnet-cidr/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/subnet-cidr/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/subnet-cidr/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/subnet-cidr/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/subnet-cidr/stdio/build.sh
node pkgs/id/apps/subnet-cidr/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app subnet-cidr
```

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

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), platform entrypoints, and build scripts:

| Field                                       | Declared value                                                                                                                                       | Verified source                                                                                                                                            |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `subnet-cidr` / `Subnet Calculator` / `0.1.0`                                                                                                        | `app.toml:2-4`, `core/App.roc:59-60` (`title`, `app_id`)                                                                                                   |
| `[app].description`                         | Work out IPv4 networks, masks and host counts, split and aggregate CIDR blocks, and expand, compress and size IPv6 prefixes with exact integer math. | `app.toml:5`                                                                                                                                               |
| `[app].primary_genre` / `genres`            | `calculator` / `["calculator", "everyday-tool"]`                                                                                                     | `app.toml:6-7`                                                                                                                                             |
| `[app].topics` / `tags`                     | `["networking", "dev"]` / `["ipv4", "ipv6", "cidr", "subnets"]`                                                                                      | `app.toml:8-9`                                                                                                                                             |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                                                             | `app.toml:12-13`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`subnet-cidr.wasm`)                                      |
| `[interfaces.web].mode` / `route`           | `adapter` / `/subnet-cidr`                                                                                                                           | `app.toml:16-17`, [`web/main.roc`](web/main.roc)                                                                                                           |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`                                            | `app.toml:20` (8 platforms)                                                                                                                                |
| `[platforms].default_surface` / `line_mode` | `semantic` / `true`                                                                                                                                  | `app.toml:21-22`, [`stdio/main.roc`](stdio/main.roc) (`App.stdio_program`, `core/App.roc:35-44`), [`stdio/build.sh`](stdio/build.sh) (`subnet-cidr-stdio`) |
| `[platforms].wasm_bundle`                   | `web/subnet-cidr-web.wasm`                                                                                                                           | `app.toml:23`, [`web/build.sh`](web/build.sh) (`--output=subnet-cidr-web.wasm`)                                                                            |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                                                        | `app.toml:24-25`, `wants =                                                                                                                                 | _model | "{}"`at`core/App.roc:66-67` (`56`inline`expect` checks) |

## Host ABI & Platform Contracts

- **World (`program/main.roc`):** binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program`, `core/App.roc:23-33`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`):** binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program`, `core/App.roc:23-33`) targeting the Web Wasm ABI v1 (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`wasm_bundle = "web/subnet-cidr-web.wasm"`).
- **Stdio (`stdio/main.roc`):** binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program`, `core/App.roc:35-44`) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & Capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol)):** [`core/App.roc`](core/App.roc) (lines 66–67) implements `wants = |_model| "{}"` (wrapped via `Panel.keep_status`; verified by `expect wants(init(0)) == "{}"` at line 1489), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (lines 24–25).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) + `workflow_dispatch`.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "subnet-cidr"`, `name = "Subnet Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `topics = ["networking", "dev"]`, `tags = ["ipv4", "ipv6", "cidr", "subnets"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/subnet-cidr"`.
- **Platforms & purity:** `supported` lists all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/subnet-cidr-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source anchors:** `App.program` (`core/App.roc:23-33`), `App.stdio_program` (`35-40`), `wants = |_model| "{}"` (`66-67`), `layout` (`75-76`), `snapshot` (`1182-1183`), `restore` (`1306-1307`), `records` (`1344-1345`), and `56` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app subnet-cidr` alongside the `roc check` and `roc test` commands above.
