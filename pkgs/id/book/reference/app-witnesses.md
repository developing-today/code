# Packaged app execution witnesses

The [current roster](app-roster.md) derives app IDs, sources and declared hosts
from tracked manifests. A host declaration is **not** a compatibility result.
This page records tasks exercised through packaged app entry points. Each
receipt applies only to the stated revision and task. See also the curated
[starter catalogue](../research/starter-catalogue.md).

## Locate untested app and host combinations

Run `python3 -I pkgs/id/scripts/app_roster.py --coverage` from the repository root. It emits the `id.app-coverage/1` JSON schema (`declared_pairs`, `recorded_pairs`, `by_surface`, `unmatched_apps`, `no_surfaces`, and `all_pairs_recorded`). Each distinct app and declared surface counts once, even when several tasks ran there. The report separates missing evidence, receipts from other revisions, explicitly requested apps outside the match and manifests with no surfaces. Without a revision filter any historical receipt counts. Use `--matrix` to inspect the actual task and run.

For a specific test cohort, supply the full tested commit, the expected app IDs and the surfaces that were exercised. Repeated filters intersect the declarations. With no host or interface filter the report includes all declared surfaces. This example checks the four games exercised in [the fresh-host run](https://github.com/developing-today-forks/fleet/actions/runs/49027060983/job/150802004237).

```sh
python3 -I pkgs/id/scripts/app_roster.py --coverage --require-complete \
  --at-revision e7d8c170472606d3e9d34cb3666fc72493063896 \
  --app delta-works --app glass-orchard --app loomdeep --app tide-lines \
  --host roc-web-wasm --host roc-world
```

Adding `--host roc-stdio` makes this example fail. Stdio ran in the [38-game playthrough](https://github.com/developing-today-forks/fleet/actions/runs/49024717132/job/150794458163) on a different revision. That run compared final stdio records, replayed scripted actions on the two Wasm hosts and exercised 256 mixed inputs per game. The later four-game run compared 16,384 commands with 100 fresh host instances. Neither run measured a physical display or used multiple machines.

`--at-revision` and `--require-complete` require `--coverage` (`--app` requires `--find`, `--matrix`, or `--coverage`), and `--require-complete` requires at least one explicit app and a full receipt SHA. It returns 1 for missing evidence, an empty match or an unsupported app in that requested set. The report compares the **current manifest set** to the **recorded revision**. It never fetches historical manifests or runs an app. A recorded task provides evidence only for that action. Browser release checks are tracked under [#24400](https://github.com/developing-today/code/issues/24400).

## Check all 51 Midway games on three hosts

The [Linux playthrough](https://github.com/developing-today-forks/fleet/actions/runs/49030628055/job/150813533379) on 2026-12-12
completed all 51 scripts. For each game, the test compared the web and Plaza
snapshots after each action, checked the result and replayed those actions plus
`records` through the native stdio binary. All 51 binaries exited successfully
and printed the same final records as the web guest. Six scripts print `null`
in the expected-winner column because they allow any winning player or a draw.
The tests still require a terminal result, check scores and reject a pending
computer turn.

After reset, the test sent 256 mixed inputs to each web guest with seed 37.
Every seventh input starting at index zero, Plaza restored the save and had to
match the snapshot, view and raw records. The largest sampled save was 118
bytes (Loomdeep). The 13 new games also ran all three difficulty levels at each
supported human count on the web guest, with final saves restored on Plaza.
Stdio only received the scripted inputs. These web guests ran in Node.

To reproduce the host checks on Fleet, run
`cd pkgs/id && nix-shell ../id-explorer/starter-tools.nix --run 'bash scripts/verify-midway.sh'`.
The [input scripts and assertions](https://github.com/developing-today/code/blob/bdd37740ebca99380b1939d76636d64729d0ecfc/pkgs/id/examples/roc-web-wasm/test/midway.mjs) pin the exact cases.
To check all **153** historical pairs against today's declarations, run from
the repository root with the full list so a missing game fails the check.

```sh
python3 -I pkgs/id/scripts/app_roster.py --coverage --require-complete \
  --at-revision bdd37740ebca99380b1939d76636d64729d0ecfc \
  --host roc-web-wasm --host roc-world --host roc-stdio \
  --app bellhop-peak --app burrow-bell --app cairn --app cistern-keep \
  --app citadel-race --app comet-rally --app compass-flip --app coral-casino \
  --app crank-castle --app crest-tricks --app crown-crossing --app delta-works \
  --app dockyard-dash --app drift-salvage --app emberhold --app euchre-table \
  --app faultline --app fleet-five --app gilded-draw --app glass-orchard \
  --app glimmer-otter --app harbor-auction --app honey-run --app lantern-boxes \
  --app lantern-karts --app lantern-lanes --app loomdeep --app moon-wheel \
  --app morris-mill --app night-ferryman --app orchard-eights --app pairs-parlor \
  --app paper-comet --app pebble-sow --app pig-picnic --app pinwheel-pier \
  --app prism-quay --app pyramid-sun --app quarry-four --app rain-diver \
  --app rune-caverns --app shutter-nine --app summit-bluff --app summit-dice \
  --app switchback --app tidal-abbey --app tide-lines --app tide-merge \
  --app twin-banco --app velvet-twenty-one --app volt-vault
```

## Recover active rooms after process loss

The [Linux endurance run](https://github.com/developing-today-forks/fleet/actions/runs/49032829388/job/150820668618) on 2026-12-12
at `ab23c112768cb5b8328b088262c6054340ec23dc` used 128 simulated players
across 64 two-player rooms, split evenly between Loomdeep and Tide Lines.
Each room processed 4,096 events, for 262,144 durable updates. Uninterrupted web
guests provided the expected state for each room. After five forced Plaza
process exits, the test checked recovery from SQLite and retries of unacknowledged
inputs. This measures loopback TCP on a single machine. It leaves wide-area
latency and a single crowded room untested.

On Fleet, build both `web/build.sh` and `program/build.sh` for each game from
`pkgs/id` inside the same Nix shell, then run
`node examples/roc-web-wasm/test/room-continuation.mjs --endurance`.
The [room test](https://github.com/developing-today/code/blob/ab23c112768cb5b8328b088262c6054340ec23dc/pkgs/id/examples/roc-web-wasm/test/room-continuation.mjs)
defines the command sequence and crash points.

## Follow a task between browser and terminal

These Linux runs on 2026-12-12 exercised the direct `web` and `cli` interfaces.
The job links include the exact commands. Both ran Chromium, Firefox and WebKit.

- [Meeting Planner](https://github.com/dezren39/fleet/actions/runs/49033759605/job/150823652962) at
  `4f221563fa1594b54cde5e7b6ab7b26adeec6f9d` passed 28 Python tests and
  five Playwright journeys per engine. The tests compared date drafts across
  the browser and fresh CLI processes, cancelled and revoked offers, retried
  them and downloaded a portable date when no handler was available.
- [Atlas Notes](https://github.com/dezren39/fleet/actions/runs/49033490734/job/150822793184) at
  `0c58e7941ef1cfb4b72c6f8468c0cc1edc4a9da9` served a fixture notebook through
  the app's HTTP handler. At 360 × 820 with touch, the browser revealed a card,
  marked it remembered and advanced a day. The terminal marked a miss. Both
  exports showed box 0 and due day 2. This checks the study handoff with a
  synthetic reader and notebook. Full Atlas search and authorization remain
  separate checks.

## Check actions in the Chromium player

The [standalone player run](https://github.com/dezren39/fleet/actions/runs/49039683062/job/150842869042)
on 2026-12-12 opened 136 Roc guests. The 12 checks below cover
interactions that previously lacked a `roc-web-wasm` receipt. Opening a guest
alone earns no receipt. The test runs the local player on Linux through Playwright,
using its own staged assets. It exercises 360 × 820 touch controls and switches
to 1200 × 900 for Chess and Bricks.

| Input                                                                                | Observed result                                                        |
| ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------- |
| Click five Tic Tac Toe cells and play two Connect Four moves with mouse and keyboard | X wins the first game. The second records X at cell 38 and two moves.  |
| Advance Cells and Chip8 once                                                         | Generation 1 and nine cycles with register V0 equal to 5, respectively |
| Dig in Burrow, deposit ore in Colony and move right while firing in Orbit            | Three cleared cells, one stored ore and ten points on the first tick   |
| Submit a caption and a post in the local Instagram and Twitter examples              | The guest records contain `Garden` and `Good day`                      |
| Start a one-second tea timer in Timers                                               | One ring                                                               |
| Select seat two in Chess and step the paused Bricks clock                            | The records identify `p2` and the displayed time increases by one      |

The [build job](https://github.com/developing-today-forks/fleet/actions/runs/49037571276/job/150836031823)
built the guests at `b7bf7a3e77f0a4861232d009e41c809b2408d638`. A separate
Realms refresh assertion failed in that job. The successful standalone run
reused those artifacts at the same commit and ran the
[player test](https://github.com/developing-today/code/blob/b7bf7a3e77f0a4861232d009e41c809b2408d638/pkgs/id-explorer/test/player-browser.mjs).
To reproduce it from `pkgs/id-explorer` on Fleet, use `starter-tools.nix` with
`browser=true`, install `playwright-core@1.63.0`, run `bash build-starter.sh`
and set `CHROME_BIN` to the Chromium executable before running
`node --experimental-transform-types test/player-browser.mjs`.

The [Loomdeep rerun](https://github.com/dezren39/fleet/actions/runs/49038853798/job/150840185071)
at `cb6de375b80a54a2415595a9168b1aa8d85d9ab5` passed the Realms refresh
check. It also opened the classic player, clicked **First day**, verified **Day 1**
and **Next day**, then followed the expedition link back to stage 2. The
Loomdeep receipt covers the classic player action. The expedition and shared
world use separate modules.

Check each revision from the repository root. These commands require the
declared web host. Direct web interfaces have separate entries.

```sh
python3 -I pkgs/id/scripts/app_roster.py --coverage --require-complete \
  --at-revision b7bf7a3e77f0a4861232d009e41c809b2408d638 --host roc-web-wasm \
  --app bricks --app burrow --app cells --app chess \
  --app chip8 --app colony --app connect-four --app instagram \
  --app orbit --app tic-tac-toe --app timers --app twitter
python3 -I pkgs/id/scripts/app_roster.py --coverage --require-complete \
  --at-revision cb6de375b80a54a2415595a9168b1aa8d85d9ab5 --host roc-web-wasm --app loomdeep
```

## Move a save to a fresh browser profile

The [portable guest run](https://github.com/dezren39/fleet/actions/runs/49033173633) exercised all 12 entries in the player's Save & move list at `4d99d50235608aa143e35426cf24c21121f0ac5c`. The test builds the actual Roc web modules. It serves each module through the isolated player route in two independent Chromium contexts with a 360 × 820 touch viewport. After the initial load, each context goes offline. Every request during editing or transfer fails the test.

The first context edits an app, saves it locally, downloads the file and continues. The second starts empty, imports the file and repeats the next action. The test compares the visible result and guest records after import and the full records after the next step. The calculator replaces its last result status with `RESTORED`. Its display, memory and tape must remain identical. The test rejects a different app, a different app version and 524,289 bytes without replacing the open session. A valid file padded with trailing spaces to 524,288 bytes still opens. Restoring connectivity and restarting must return to the original fresh state.

From `pkgs/id-explorer`, install `playwright-core@1.63.0` and run `nix-shell starter-tools.nix --arg browser true --run 'bash test/portable-browser.sh'` on Fleet. To check the receipt set from the repository root, run

```sh
python3 -I pkgs/id/scripts/app_roster.py --coverage --require-complete \
  --at-revision 4d99d50235608aa143e35426cf24c21121f0ac5c --host roc-web-wasm \
  --app checklist --app obsidian --app sheets --app jira \
  --app mind-map --app sticky-didit --app phpbb --app irc \
  --app calc-basic --app sketch --app cloud-cobbler --app basalt-borough
```

This covers offline editing after loading the shell. A cold offline launch, a physical phone, cross-browser compatibility and the public deployment remain separate checks. Chat and Forum use only local guest data.

## Find candidates for a host pair

From a repository checkout with Python 3.11 or later, ask for the intersection
of all the declarations you need. Use the first query for apps that declare
both interface tables and the second for programs that declare both runtimes.

```sh
python3 -I pkgs/id/scripts/app_roster.py --find --interface web --interface cli
python3 -I pkgs/id/scripts/app_roster.py --find --host roc-stdio --host roc-html
```

Atlas Notes has direct interfaces. A program with a stdio adapter can lack a
CLI command table. Keep those queries separate unless you need both contracts.
You can combine filters, repeat them or omit them to return every tracked app.
Names match exactly. An unknown name yields a successful empty list.

The JSON format `id.app-declarations/1` records the required names, app IDs,
host lists and interface table names. Its manifest hash covers all inputs,
including excluded apps. A table name alone says nothing about its completeness.
Run each candidate through its normal entry point before recording a pass.

## Inspect evidence by app

Run `python3 -I pkgs/id/scripts/app_roster.py --matrix` with any of the same
filters. Filters select apps. Each matching app retains every declared host and
interface, including untested ones. An empty surface list means the manifest
declares neither. A receipt for a WebAssembly runtime does not certify a web
interface, even when both are in the same package.

The `id.app-evidence/1` JSON distinguishes `unverified` from `historical-receipt`.
Read the task, run and source revision before using a receipt. These are
selected successful observations. They do not predict the current build.
The manifest digest identifies the candidate set only.

To record another observation, append a table to the [receipt ledger](app-receipts.toml).
Use the exact app ID, a declared `host:name` or `interface:name`, a specific
task, the full source commit and the Fleet run URL. Confirm the target
command and observed result in that run first. The roster check validates the
record shape offline. Removed surfaces retain their history in the ledger and
disappear from the current matrix.

## Try a task across two hosts

### Find a meeting time without a calendar account

In [Meeting Planner](../../apps/meeting-planner/README.md), use Python 3.11 or later
with IANA time zone data. Run from the repository root.

```sh
cd pkgs/id/apps/meeting-planner
python3 planner.py plan --at 2026-03-12T08:30 --from-zone America/Chicago --zones Europe/London --minutes 30
python3 planner.py serve
```

Open the printed URL and enter the same date, local time, cities and duration.
The first shared slot starts at 09:00 Chicago time and 14:00 London time.
Download the suggested calendar event. The [cross-host run](https://github.com/dezren39/fleet/actions/runs/48884975530)
compared the file with terminal output and exercised a skipped and a repeated
local hour. The example uses a fixed date so the expected offset is reproducible.

### Read a note without JavaScript

Start [Atlas Notes](../../apps/atlas-notes/README.md) with its local session helper.
Publish the sample notes as Reader A and grant Reader B the orchard revision.
Choose **Search using basic HTML** at `/atlas-notes`. As Reader B, search for
`orchard` and open `note-a` at `r2`. Repeat the search, revoke from the
other host before opening, and expect the old result to be refused.
The [basic HTML run](https://github.com/dezren39/fleet/actions/runs/48888050243)
exercised Chromium without scripts and a Lynx form submission. Lynx is a text
browser using the web interface. Its receipt stays separate from the CLI.

## Coverage and receipts

The [QOTD manifest](../../apps/qotd/app.toml) and
[tic-tac-toe manifest](../../apps/tic-tac-toe/app.toml) both declare these hosts:

| Declared host  | QOTD (`qotd`, `social`)    | Tic-tac-toe (`tic-tac-toe`, `board`)                                     |
| -------------- | -------------------------- | ------------------------------------------------------------------------ |
| `roc-world`    | Unverified here            | Unverified here                                                          |
| `roc-web-wasm` | Unverified here            | Pass: Chromium player above (`b7bf7a3e77f0a4861232d009e41c809b2408d638`) |
| `roc-stdio`    | Pass: native session below | Pass: native session below                                               |
| `roc-html`     | Unverified here            | Unverified here                                                          |
| `roc-gopher`   | Unverified here            | Unverified here                                                          |
| `roc-gemini`   | Unverified here            | Unverified here                                                          |
| `roc-telnet`   | Unverified here            | Unverified here                                                          |
| `roc-ssh`      | Unverified here            | Unverified here                                                          |

“Unverified here” means this ledger has no execution receipt for that app/host;
it does not mean unsupported or known broken. A passing `roc-stdio` session (or
a `roc-web-wasm` receipt for one app) does not prove any other declared host,
adapter, or app. Receipts are revision-specific,
not promises that every subsequent revision or operating system works.

### Recorded native receipts — 2026-12-11 UTC

Both receipts come from the **completed, successful** Fleet run
[48729870637](https://github.com/dezren39/fleet/actions/runs/48729870637/job/149796355197)
on GitHub-hosted Linux x86_64 at source revision
[`6d09a4a870e03fa842a6b7567ffb9e5f53733cba`](https://github.com/developing-today/code/tree/6d09a4a870e03fa842a6b7567ffb9e5f53733cba).
The dispatched command extracted and executed the first `bash` fence from
[this page at that revision](https://github.com/developing-today/code/blob/6d09a4a870e03fa842a6b7567ffb9e5f53733cba/pkgs/id/book/reference/app-witnesses.md).
Toolchain: Roc `nightly-2026-10-04-130536d`, Zig 0.16 via the ID flake;
`ID_DISPLAY=text`. Each native process exited zero; the harness checked output
and absence of ESC bytes, then printed a JSON `RECEIPT` with the source revision.

| App                     | Host / normal entry point                                                                                             | Input lines, in order                      | Observed result at 06:44:01 UTC                                                                                      |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------- |
| `qotd` (`social`)       | `roc-stdio` / `pkgs/id/apps/qotd/stdio/qotd-stdio` after `bash pkgs/id/apps/qotd/stdio/build.sh`                      | `date 2026-12-11`, `clear_corpus`, `quit`  | Pass: corpus 10, index 7, Butler Lampson quote; clearing yielded corpus 0, fallback true, Dijkstra quote; `BYE qotd` |
| `tic-tac-toe` (`board`) | `roc-stdio` / `pkgs/id/apps/tic-tac-toe/stdio/tic-tac-toe-stdio` after `bash pkgs/id/apps/tic-tac-toe/stdio/build.sh` | `0`, `3`, `1`, `4`, `2`, `records`, `quit` | Pass: `XXXOO----  plays=5 winner=X`; records parsed with board `XXXOO----`, plays 5, winner X; matching `BYE`        |

Selected stdout retained here so the observed result survives run-log expiry:

```text
QOTD date=2026-12-11 corpus=10 fallback=false index=7 banner_chars=98
BANNER: "All problems in computer science can be solved by another level of indirection." — Butler Lampson
QOTD date=2026-12-11 corpus=0 fallback=true index=0 banner_chars=66
BANNER: "Simplicity is prerequisite for reliability." — Edsger W. Dijkstra
CORPUS_CLEARED fallback=true
BYE qotd
XXXOO----  plays=5 winner=X
{"board":"XXXOO----","plays":5,"winner":"X","app_result":{"app_id":"tic-tac-toe","result_kind":"match","players":["X","O"],"outcome":"X","summary":"X wins in 5 plays"}}
BYE XXXOO----  plays=5 winner=X
```

That run also passed the book structure/link check (131 chapters, zero errors)
and manifest freshness check (71 manifests). Its stdout is in the job log, not
a published `fleet-output` artifact: the initial command wrote beneath a nested
`target/` directory. The reproduction command below now honors `FLEET_OUTPUT_DIR`
and strengthens the quote oracle to assert the observed banners, not only state
headers. Those harness improvements do not retroactively change the recorded run.

## Reproduce the native sessions

From the repository root on **Linux x86_64**, run the following command. It uses
the ID flake's pinned Roc compiler and Zig 0.16, builds the actual app entry points,
and feeds lines through the native `roc-stdio` host (no mocked app or platform).
The oracle is the documented app protocol: a date-selected quote and empty-corpus
fallback for QOTD, and the five-move X win plus records for tic-tac-toe. A nonzero
build/session exit, timeout, missing expected state or ESC byte fails the command.
These are smoke/acceptance witnesses, not exhaustive game or quote property tests.

```bash
nix shell --impure --expr '
  let f = builtins.getFlake (toString ./pkgs/id);
      p = f.inputs.nixpkgs.legacyPackages.x86_64-linux;
  in p.buildEnv { name = "id-app-witnesses"; paths = [
    (p.callPackage ./pkgs/id/nix/roc.nix {}) p.zig_0_16 p.python3
  ]; }
' --command python3 -I - <<'PY'
import json
import os
from pathlib import Path
import subprocess

revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
out = Path(os.environ.get("FLEET_OUTPUT_DIR", "target/fleet-output"))
out.mkdir(parents=True, exist_ok=True)
cases = [
    ("qotd", "date 2026-12-11\nclear_corpus\nquit\n", [
        "QOTD date=2026-12-11 corpus=10 fallback=false index=7",
        'BANNER: "All problems in computer science can be solved by another level of indirection." — Butler Lampson',
        "corpus=0 fallback=true",
        'BANNER: "Simplicity is prerequisite for reliability." — Edsger W. Dijkstra',
        "CORPUS_CLEARED fallback=true", "BYE qotd",
    ]),
    ("tic-tac-toe", "0\n3\n1\n4\n2\nrecords\nquit\n", [
        "READY ---------  plays=0 next=X",
        "XXXOO----  plays=5 winner=X", "BYE XXXOO----  plays=5 winner=X",
    ]),
]
for app, lines, expected in cases:
    subprocess.run(["bash", f"pkgs/id/apps/{app}/stdio/build.sh"], check=True)
    binary = f"pkgs/id/apps/{app}/stdio/{app}-stdio"
    result = subprocess.run([binary], input=lines, text=True,
                            capture_output=True, timeout=30, check=True,
                            env={**os.environ, "ID_DISPLAY": "text"})
    (out / f"{app}-stdio.stdout.txt").write_text(result.stdout)
    (out / f"{app}-stdio.stderr.txt").write_text(result.stderr)
    print(result.stdout, end="")
    assert "\x1b" not in result.stdout, (app, "unexpected ESC")
    for value in expected:
        assert value in result.stdout, (app, "missing", value)
    if app == "tic-tac-toe":
        records = [json.loads(line) for line in result.stdout.splitlines()
                   if line.startswith("{")]
        assert any(r.get("board") == "XXXOO----" and r.get("plays") == 5
                   and r.get("winner") == "X" for r in records), records
    receipt = {"app": app, "host": "roc-stdio", "revision": revision,
               "result": "pass", "input": lines, "expected": expected,
               "platform": "Linux x86_64", "display": "text"}
    (out / f"{app}-stdio.receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print("RECEIPT " + json.dumps(receipt, sort_keys=True))
PY
```

## Add or update a witness

1. Read the app's tracked `app.toml` and compare it with the generated roster.
   Use only a declared host for a positive witness; distinguish a removed or
   explicitly unsupported host from one that simply has no receipt.
2. Choose the host's normal entry point and a small observable user interaction.
   State the expected result before running it. Library `roc test` results or a
   manifest declaration alone do not establish that an adapter runs.
3. Push the revision, then dispatch the command remotely with
   `fleet queue dispatch --repo developing-today/code --ref <full-sha> --command '<command>' --dispatch --json`.
   For the examples above, use the complete fenced command. Retain the returned
   portable run ID and URL. The command writes to Fleet's `FLEET_OUTPUT_DIR`
   (locally, `target/fleet-output/`); the workflow publishes `fleet-output`.
   Save its receipt JSON and stdout with the run logs before
   artifact/log retention expires.
4. Inspect the **terminal** run outcome and the app output, not just successful
   dispatch or compilation. Record each app, host, source revision, date,
   platform/toolchain, exact command/input, run/job URL and observed result in
   this page. Preserve older receipts when replacing them, marking stale or
   superseded evidence instead of relabelling it as current. If the execution
   fails, record failure and its limitation; never promote it to a pass.
5. Update the coverage table only for the app/host actually exercised. Keep every
   other declared host explicitly unverified; do not generalize a native Linux
   result to another architecture, browser or protocol.
6. For manifest additions/removals/renames or host edits, regenerate rather than
   hand-editing the roster:
   `python3 -B pkgs/id/scripts/app_roster.py --write`.
   Link new maintained witness pages from `SUMMARY.md`, then run the cheap checks:
   `python3 -B scripts/docs-check/check_books.py --book id` and
   `python3 -B pkgs/id/scripts/app_roster.py --check`.
   These checks validate book structure/links and manifest freshness; **they do
   not execute apps, validate remote run outcomes, or prove host compatibility**.

## Living Roc Host ABI Cross-Reference

App witness records covering Roc world, browser Wasm, or stdio hosts under `pkgs/id/` must align with the living Roc host ABI contracts audited at `86564c3742e2`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (native `x64musl` and `arm64musl` 3-callback stdio platform: `roc_init`, `roc_update`, `roc_view`).
- **Capability protocol:** [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md), [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`-`60` min per-job timeouts), and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`).
