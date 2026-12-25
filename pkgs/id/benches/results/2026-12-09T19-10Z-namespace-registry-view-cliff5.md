# The served registry view after the lookalike fix (#18847 cliff 5)

- attempted: 2026-12-09, one dispatch on Blacksmith (4 vCPU), run
  [47885531728](https://github.com/developing-today/code/actions/runs/47885531728),
  timing three commits in turn on the same runner
- before: `af0f11e28f` (bench change only, view as on main)
- middle: `b5da923962` (lookalikes found by a map from normalized
  name to worlds, not by a scan of every served row)
- after: `caca757220` (the map holds only the names the view shows,
  ASCII names skip the NFKC pass, and hex ids are encoded only for
  rows that have a lookalike); the same run passed
  `cargo test -p id-sync` (all suites green) and `cargo clippy -p
id-sync --all-targets` raised nothing in the changed lines
- build: `cargo bench` profile (optimized)
- workload: `namespace_resolution` as in the
  [2026-12-07 record](2026-12-07T17-40Z-namespace-resolution-cliff5-indexed.md),
  plus the served view (`registry_view::query`, behind the registry
  endpoint and `id registry browse`) timed as a browse and as a search
  for one name. Oracles: the browse returns every world once at seq 3
  with no lookalikes, and each search returns the one sampled world.
  Every case met its oracle (50 of 50 at each size).

## Served view (p50 ms)

| Entries | Browse before | Browse middle | Browse after | Search before | Search middle | Search after |
| ------: | ------------: | ------------: | -----------: | ------------: | ------------: | -----------: |
|  10,000 |       325.870 |        48.523 |       26.440 |         9.807 |        42.260 |       10.560 |
|  30,000 |     3,112.748 |       192.643 |      174.411 |        75.626 |       103.877 |       74.679 |
| 100,000 |       not run |       not run |      870.950 |       not run |       not run |      327.126 |

The resolver's own browse and attributed search stayed where the
2026-12-07 fix left them (11.1 ms and 8.1 ms at 3 × 10⁴, 69 ms and
40 ms at 10⁵).

## What it shows

The served view was still quadratic after the resolver fix: to list a
row's lookalikes it scanned every served row for the same normalized
name, so a browse of 3 × 10⁴ worlds took 3.1 s. Grouping worlds by
normalized name makes the browse linear, 174 ms at 3 × 10⁴ (18 times
faster) and 871 ms at 10⁵.

The first version built that map over every served world even for a
one-name search, which made the search slower than the scan it
replaced (42 ms against 10 ms at 10⁴). Building groups only for the
names the view will show, and normalizing ASCII names without the
Unicode pass, brings the search back to its old cost while keeping
the browse gain.

What remains is per-world work the view does for every row it serves:
normalizing each name once and encoding the response. A search for
one name still scans every listed entry, as the resolver's does;
only a text index would remove that term. These are CI-class numbers
that give the curve's shape, not latency commitments.
