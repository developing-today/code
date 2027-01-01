# Meeting Planner

Choose a time for a cross-zone meeting and export the selected slot to a calendar. One Python application drives the browser and terminal. Both use IANA timezone rules for the meeting date, including weeks when two countries change clocks on different dates.

## Run

Use Python 3.11 or later with an IANA time zone database. Most Linux and macOS installations include one; use the Python `tzdata` package on systems without it. From this directory:

```sh
python3 planner.py serve
```

Open the printed local URL. Enter the starting clock time and zone, the other zones, and the meeting duration. The results give the requested start and end in each zone and list starts at 30-minute increments over the next 24 hours when the full meeting fits Monday through Friday, 09:00 to 17:00 everywhere. These hours do not account for personal calendars or public holidays. A spring-forward gap is refused; choose the earlier or later occurrence when clocks repeat a time.

```sh
python3 planner.py plan --at 2026-03-12T08:30 --from-zone America/Chicago --zones Europe/London --minutes 30
python3 planner.py calendar --at 2026-03-12T08:30 --from-zone America/Chicago --zones Europe/London --minutes 30 --offset 30 > meeting.ics
```

The first common slot in that example is 09:00 in Chicago and 14:00 in London. Use a listed offset to export a suggestion, or leave it at zero to export the requested time. Both interfaces emit a UTC iCalendar event with a stable UID for the same start, end and title. Import the file into your preferred calendar. Local daylight-saving results depend on the installed timezone database.

### Arcade Quarter (challenge mode)

```sh
python3 planner.py arcade            # interactive, fresh shuffle; --seed N for a fixed one
python3 planner.py arcade --seed 1 --actions Z,H,R,Q   # scripted button presses
```

Five escalating scheduling-puzzle rounds (more zones, longer meetings, more candidate starts, including a US/UK daylight-saving divergence week). Each round lists candidate starts with their local time in every zone; exactly one fits Monday–Friday, 09:00–17:00 everywhere for the full meeting, computed with the same working-hours logic as `plan`. The prompt never marks which start fits, and shows the goal, the danger, score and lives above a state-aware `Buttons:` row listing exactly the single-letter commands accepted right now (type one and press Enter; there are no hidden word commands). Press a start letter (`A`, `B`, …) to choose: a correct start scores 100 points plus 50 per round reached, a wrong start costs 25 points and one of three lives and is eliminated. `H` buys a hint that eliminates one wrong start for points (30, rising by round, per hint and per level; the score can go negative, and once only two starts remain, further hints are refused uncharged). `N` advances after solving a round, `R` restarts, `Q` quits; invalid buttons are reported and cost nothing. Solve all five rounds to win — a perfect run scores 1000 and grades S (A from 800, B from 600, C from 400, D from 0, F below 0, all reachable by spending on hints and wrong picks); lose all three lives and the game ends, revealing the fitting start and grading at best D, while quitting an unfinished run grades F. Restarting keeps the seed setup but reshuffles every round, so a revealed or memorised answer cannot be replayed; restarting after a win starts the next level with pricier hints.

### Open a typed date selection

The versioned selection contract is `pkgs/id/contract/calendar-date-selection.v1.schema.json`; a synthetic fixture is in `pkgs/id/contract/examples/calendar-date-selection.v1.json`. It carries one calendar date and an expiry, not a note body or account details. To preview a local draft from the fixture:

```sh
python3 planner.py draft --selection-file ../../contract/examples/calendar-date-selection.v1.json --from-zone America/Chicago
```

The browser accepts the same selection at `/meeting-planner/handoff?date=2026-03-08&expires_at=2030-03-08T18%3A00%3A00Z`. A review shows the date, UTC expiry and available destinations. Decline to leave the review. Open a draft to prefill the editable meeting form. Cancel returns to the planner. These actions leave the source unchanged.

### Choose a destination

The terminal commands `review` and `draft` and the local server `serve` accept `--date-destinations`. The local host supplies this list. A file cannot register or run a handler.

| Setting           | Behavior                                                                                                                      |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `none`            | Download the portable JSON in the browser or use `python3 planner.py portable --selection-file date.json > copy.json`.        |
| `local` (default) | Start a 30-minute team meeting at 09:00.                                                                                      |
| `utc`             | Start a 30-minute meeting at 09:00 UTC, regardless of the selected zone.                                                      |
| `both`            | Pick a destination in the browser or pass `--recipient meeting-planner-utc` or `--recipient meeting-planner` to the terminal. |

These are two local presets inside Meeting Planner. Neither opens an external calendar. The chosen date stays the same in the destination zone. Once a handler disappears, a link naming it fails without switching destinations.

### Move a draft between the terminal and browser

Use a private directory and the synthetic fixture. This opt-in workflow stores the date selection in a local SQLite file. Each offer gets its own ticket, even if two dates match.

```sh
python3 planner.py review --selection-file ../../contract/examples/calendar-date-selection.v1.json --issue --journal drafts.db --date-destinations both
python3 planner.py serve --journal drafts.db --date-destinations both
```

Replace `TICKET` with the printed value. Open `http://127.0.0.1:18691/meeting-planner/handoff?ticket=TICKET&origin=America%2FChicago` in a browser on the same device. Choose **meeting-planner-utc** and **Save initial draft**. Reopen the same draft with the first command below. The second command repeats the save if you missed the response.

```sh
python3 planner.py draft --ticket TICKET --journal drafts.db --date-destinations both
python3 planner.py draft --ticket TICKET --journal drafts.db --date-destinations both --save --recipient meeting-planner-utc --from-zone America/Chicago
```

The first successful save fixes the destination and time zone. The journal reconstructs the initial draft using that preset. Edits in the meeting form apply to event export separately. To withdraw a pending offer, choose **Revoke handoff** in the review or run `python3 planner.py review --ticket TICKET --journal drafts.db --revoke`. Declining or cancelling alone leaves the offer usable until expiry. Revocation cannot undo a save or withdraw a downloaded copy.

Treat ticket links and the journal as private. Anyone with a ticket and access to the running server can view or decide a pending offer. URLs may persist in browser history. The journal is plaintext and expires access when the selection expires, including for saved drafts. It retains expired rows on disk until you explicitly clean them up. To preview
the next batch of up to 100 rows, run `python3 planner.py prune-expired --journal drafts.db`.
Add `--apply` to remove that batch from the existing journal. This does not touch
source files, downloaded copies or unexpired drafts. It is not secure erasure of
the SQLite file or its backups. Export an event before expiry for lasting use. Portable JSON contains only the version, content type, action, date and expiry. A portable copy works independently of the ticket.

This app follows ID's unpacked local-service convention. Its browser interface binds to loopback. No private calendar credentials or hosted storage are needed.

## Prior art and verification

The date-sensitive city comparison and calendar hand-off follow [timeanddate's Meeting Planner](https://www.timeanddate.com/worldclock/meeting-help.html). Zone transitions come from the [IANA Time Zone Database](https://www.iana.org/time-zones); the export uses [RFC 5545](https://www.rfc-editor.org/rfc/rfc5545). Existing ID personal and shared calendar apps handle event storage and free/busy publication under [#21552](https://github.com/developing-today/code/issues/21552).

Run `python3 -I -m unittest discover -s pkgs/id/apps/meeting-planner -p 'test_*.py' -v` from the repository root on Fleet for the parser, CLI, expiry and concurrent-save checks. From `pkgs/id/e2e`, after installing the locked Bun dependencies and Chromium, run `bun ./node_modules/@playwright/test/cli.js test -c meeting-planner.config.ts` on Fleet. The verifier starts the real loopback service, uses Chromium controls, downloads its event, and compares it with output from the actual CLI. It checks the US/UK DST divergence, a skipped time, both repeated-hour choices and a previous-day rollover. The suite also checks that the browser and CLI show the same typed-date draft, that closing the browser draft leaves the source fixture unchanged, and that both entry points refuse expired selections (#22595). The cancel link does not revoke a portable selection. [Tracking issue #22574](https://github.com/developing-today/code/issues/22574)

## Manifest Contract (`app.toml`)

| Field                                 | Declared Value                                                                        |
| ------------------------------------- | ------------------------------------------------------------------------------------- |
| `app.id` / `app.name` / `app.version` | `meeting-planner` / `Meeting Planner` / `0.1.0`                                       |
| `app.primary_genre` / `app.genres`    | `calculator` / `["calculator", "everyday-tool"]`                                      |
| `program.kind` / `program.source`     | `local-service` / `planner.py`                                                        |
| `interfaces.cli.commands`             | `plan`, `calendar`, `draft`, `portable`, `review`, `prune-expired`, `serve`, `arcade` |
| `interfaces.web.mode` / `route`       | `direct` / `/meeting-planner`                                                         |
| `resources.files`                     | `meeting.py`, `selection.py`                                                          |
| `platforms.supported`                 | `[]` (local-service app; no Roc hosts)                                                |

## Scheduled CI coverage

Scheduled CI exercises [`planner.py`](planner.py) and the browser suite in
[`id-check.yml`](../../../../.github/workflows/id-check.yml) (scheduled daily at
`41 8 * * *` UTC plus `workflow_dispatch`, tracked in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)):

- `guard` job (`timeout-minutes: 10`, runs on schedule and `workflow_dispatch`): runs `python3 -I -m unittest discover -s pkgs/id/apps/meeting-planner -p 'test_*.py' -v`.
- `app-browsers` job (`timeout-minutes: 60`, `workflow_dispatch` only): runs Playwright with [`../../e2e/meeting-planner.config.ts`](../../e2e/meeting-planner.config.ts).

## Host ABI & Platform Contract

- Declares `[program] kind = "local-service"` (`source = "planner.py"`) with
  `[platforms] supported = []` in `app.toml`, explicitly opting out of the
  world-pane mux's legacy `roc-world` fallback.
- Exposes direct CLI (`plan`, `calendar`, `draft`, `portable`, `review`,
  `prune-expired`, `serve`, `arcade`) and direct HTTP (`route = "/meeting-planner"`)
  interfaces rather than a Roc Wasm or stdio guest module.
- Distinct from the Wasm guest contracts in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1)
  and [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)
  (Web Wasm ABI v1).

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`planner.py`](planner.py) (853 lines), [`meeting.py`](meeting.py), and [`selection.py`](selection.py) at base commit `f7eee7505c93` confirms **zero manifest/source drift**:

- **Identity & program:** `id = "meeting-planner"`, `name = "Meeting Planner"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "local-service"`, `source = "planner.py"`.
- **CLI & web interfaces:** `[interfaces.cli] commands` (`plan`, `calendar`, `draft`, `portable`, `review`, `prune-expired`, `serve`, `arcade`) match `planner.py:705-730` subparsers verbatim, and `[interfaces.web] mode = "direct"`, `route = "/meeting-planner"` matches `ROUTE = "/meeting-planner"` at `planner.py:23`.
- **Resources & platforms:** `[resources] files = ["meeting.py", "selection.py"]` both exist in `pkgs/id/apps/meeting-planner/`, and `[platforms] supported = []` explicitly opts out of legacy `roc-world` mux fallback.
- **Verification:** Run `python3 -I -m unittest discover -s pkgs/id/apps/meeting-planner -p 'test_*.py' -v` on Fleet.
