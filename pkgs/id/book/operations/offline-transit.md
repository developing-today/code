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

cargo build --locked -p id-core --example gtfs_stop_board
board="${CARGO_TARGET_DIR:-target}/debug/examples/gtfs_stop_board"
"$board" --find-stop "Central" "$d" > "$d/matches.json"
cat "$d/matches.json"
"$board" --output "$d/stop-favorite.json" --create-favorite "$d" America/Chicago stop-a
"$board" --favorite "$d/stop-favorite.json" "$d" 2024-07-04 > "$d/departures.json"
"$board" --html --output "$d/stop-board.html" --favorite "$d/stop-favorite.json" "$d" 2024-07-04
"$board" --favorite "$d/stop-favorite.json" "$d" 2024-07-03 > "$d/no-service.json"
"$board" --favorite "$d/stop-favorite.json" "$d" 2024-08-01 > "$d/outside-coverage.json"
printf 'Open this local file in your browser: %s\n' "$d/stop-board.html"
```

The search returns `stop-a`, the exact ID you pass to `--create-favorite`. A name is not an ID: if multiple stops have the same name, choose the matching ID explicitly. A favorite keeps the stop ID and agency timezone, not the feed or a route. You can copy the favorite to another device with the board tool and a compatible local feed. `--output` only creates new files. To refresh a board, give the next file a new name.

## Read the time and coverage

- **`25:10:00` is 1:10 a.m. the next calendar day**, still counted under the July 4 service day. The board also shows UTC. Choose the agency timezone, not your handset timezone, when you make the favorite.
- **Covered, but no departures** means the selected day falls inside the schedule's date range and no matching service was found. The July 3 sample has this result.
- **Outside or unknown coverage** means the data does not establish service on that date. The August 1 sample shows this. Do not use it to conclude no bus runs.

The terminal JSON and local HTML show the first three scheduled services for the selected service day, not a live countdown. Keep your last valid board if a new input fails. The tool supports a bounded subset of schedule files and is not a general-purpose feed importer. It does not download, refresh, or replace schedules for you.
