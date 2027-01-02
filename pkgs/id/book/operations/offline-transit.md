# Keep a transit stop board offline

Find a stop once, save it as a favorite, and open a small browser board when you do not have a connection. This example reads a local GTFS schedule. It does not need GPS, a sign-in, or a running ID server. It does not show delays, live arrivals, or whether a bus actually ran.

## Try it with a synthetic feed

Run this from `pkgs/id` with the pinned ID development tools. The initial Cargo build may fetch dependencies. After that, the example reads local files only. Every file below lives in a new temporary directory; no real feed or favorite is changed.

```bash
set -eu
d=$(mktemp -d)
printf 'stop_id,stop_name\nstop-a,Central Depot\nstop-b,West Depot\n' > "$d/stops.txt"
printf 'service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nholiday,0,0,0,0,0,0,0,20240701,20240731\n' > "$d/calendar.txt"
printf 'service_id,date,exception_type\nholiday,20240704,1\n' > "$d/calendar_dates.txt"
printf 'route_id,service_id,trip_id,trip_headsign\nr1,holiday,night-bus,Holiday Special\n' > "$d/trips.txt"
printf 'trip_id,arrival_time,departure_time,stop_id,stop_sequence\nnight-bus,25:10:00,25:10:00,stop-a,1\n' > "$d/stop_times.txt"

nix develop . --command cargo build --locked -p id-core --example gtfs_stop_board
board="${CARGO_TARGET_DIR:-target}/debug/examples/gtfs_stop_board"
"$board" --find-stop "Central" "$d" > "$d/matches.json"
cat "$d/matches.json"
"$board" --output "$d/stop-favorite.json" --create-favorite "$d" America/Chicago stop-a
"$board" --favorite "$d/stop-favorite.json" "$d" 2024-07-04 > "$d/departures.json"
"$board" --html --output "$d/stop-board.html" --favorite "$d/stop-favorite.json" "$d" 2024-07-04
"$board" --favorite "$d/stop-favorite.json" "$d" 2024-07-03 > "$d/no-service.json"
"$board" --favorite "$d/stop-favorite.json" "$d" 2024-08-01 > "$d/outside-coverage.json"
"$board" --html --output "$d/historical-board.html" --as-of 2024-08-01 \
  --favorite "$d/stop-favorite.json" "$d" 2024-07-04
printf 'Open this local file in your browser: %s\n' "$d/stop-board.html"
```

The search returns `stop-a`, the exact ID you pass to `--create-favorite`. A name is not an ID: if multiple stops have the same name, choose the matching ID explicitly. A favorite keeps the stop ID and agency timezone, not the feed or a route. You can copy the favorite to another device with the board tool and a compatible local feed, or query a stop directly without saving a favorite via `gtfs_stop_board [--html] [--output NEW_FILE] [--as-of YYYY-MM-DD] DIR IANA_TZ YYYY-MM-DD STOP_ID`. Flags must appear in that order (`--html`, then `--output`, then `--as-of`) before `--favorite`, `--create-favorite`, or the direct positional arguments; `--find-stop TEXT DIR` writes JSON to stdout and rejects `--html`, `--output`, and `--as-of`. `--output` only creates new files. To refresh a board, give the next file a new name.

## Read the time and coverage

- **`25:10:00` is 1:10 a.m. the next calendar day**, still counted under the July 4 service day. For this summer example the agency-local column shows July 5 at 01:10 with the Chicago offset, alongside UTC. At a clock change, use the agency-local date and offset rather than interpreting extended GTFS hours as literal wall time. Choose the agency timezone, not your handset timezone, when you make the favorite.
- **Covered, but no departures** means the selected day falls inside the schedule's date range and no matching service was found. The July 3 sample has this result.
- **Outside or unknown coverage** means the data does not establish service on that date. The August 1 sample shows this. Do not use it to conclude no bus runs.

The historical board demonstrates a different case: July 4 is covered, but by
August 1 the feed dates have ended. `--as-of` takes a date you supply, not the
computer's clock. It adds a separate feed-age warning, without hiding departures
for the historical service day. Use a current feed when you are planning travel,
and keep the old board if you need the historical record.

The terminal JSON and local HTML show the first three scheduled services for the selected service day, not a live countdown. Keep your last valid board if a new input fails. The example (`pkgs/id/crates/id-core/examples/gtfs_stop_board.rs`) enforces bounded parsing limits (`GtfsFeedLimits`, `FAVORITE_MAX_BYTES = 4096`, `STOP_RESULT_LIMIT = 20`) over a subset of GTFS schedule files and is not a general-purpose feed importer. It does not download, refresh, or replace schedules for you.

## Living specifications and CI contract

- Core capability and guest-host contracts live in the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), [Plaza ABI v1](../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), [Web Wasm ABI v1](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and the native `x64musl` and `arm64musl` 3-callback [`roc-stdio`](../../examples/roc-stdio/platform.roc) platform (`roc_init`, `roc_update`, `roc_view`).
- Scheduled checks and automation cadences are tracked in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md) and governed for producer handoff by [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) (flat `r3` contract), with workspace verification wired in [id-check.yml](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
