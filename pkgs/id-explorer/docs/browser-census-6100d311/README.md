# Browser modules staged on December 28

The [module inventory](modules.tsv) covers 381 apps in one candidate catalog.
Between 06:49 and 06:57 UTC on December 28, 2026, four Fleet jobs checked
each staged file against its catalog digest and exercised every module.
The 381 app IDs, 381 ID/version/digest triples and 381 module digests
are distinct. Two service entries have no browser module and are excluded.
This measures a staged candidate. Public release verification belongs to
[#32290](https://github.com/developing-today/code/issues/32290).

**Correction to the weight column.** The original scanner could read
vector operands as instructions. The weights below and in the TSV are
historical readings from that version. Do not use them for current capacity
decisions. Recompute from the exact module bytes with the corrected
`functionWeight` in [#34667](https://github.com/developing-today/code/issues/34667).
The recorded digests, byte sizes and interactive checks do not depend
on the scanner's count.

## Module sizes

| Bytes        |       Total |  Median |     p90 |     p95 |       p99 |
| ------------ | ----------: | ------: | ------: | ------: | --------: |
| Raw Wasm     | 212,788,227 | 349,813 | 677,271 | 858,328 | 5,989,229 |
| Gzip level 9 |  61,464,284 | 111,714 | 200,850 | 237,928 | 1,717,315 |

Counts below use strictly greater than. A large app can contribute to
multiple rows. Percentiles use nearest rank. These observations leave
the existing exceptions, budgets and execution checks unchanged.

| Raw size threshold | Decimal, kB and MB | Binary, KiB and MiB |
| ------------------ | -----------------: | ------------------: |
| 400                |                163 |                 159 |
| 500                |                108 |                 101 |
| 750                |                 27 |                  26 |
| 1 MB or MiB        |                 15 |                  15 |
| 5 MB or MiB        |                  4 |                   4 |

See the [prior published inventory](../browser-census-51779329917/README.md)
for the five documented compiler exceptions. This run used the repository
recipes, including the existing development backend selections. Size
warnings were enabled. The largest measured function weight was 8,406,288
in Star Sector BBS. Guildhall Frontier measured 6,629,620 after #34550,
down from 24,922,171. The enforced maximum remains 12,000,000.

## What one player received

The same Checklist module appears in the [signed opening exercise](https://github.com/developing-today/fleet/actions/runs/52192114270)
at SHA-256 `8877b1ef1245e40e58e6f5e22ee1f4b05a44e65e9953e831ee02645088b08028`.
The three authorized source files totaled 87,963 bytes. The compiled
module was 543,850 bytes. The signed opening measured 179,553 gzip bytes
with its encoder. The candidate census used Node gzip level 9 and measured
179,350 for the same digest. Neither number is a boot transfer estimate.

| Private host measurement                                  |             Cold |             Warm |
| --------------------------------------------------------- | ---------------: | ---------------: |
| Pack requests                                             |                1 |                0 |
| Pack response body bytes                                  |          155,868 |                0 |
| Local hits and bytes                                      |          0 and 0 |    2 and 544,515 |
| Boot, ms                                                  |             34.7 |              9.8 |
| Fetch and pack verification, ms                           |    13.3 and 20.2 |         No fetch |
| Worker verification, instantiation and initialization, ms |   33.6, 3.4, 0.8 |   26.3, 2.6, 0.7 |
| First guest view from worker start, ms                    |             53.6 |             44.6 |
| Demo, restore and replay, ms                              | 99.8, 58.6, 88.3 | 88.7, 65.1, 87.1 |
| Additional demo graph requests and bytes                  |          0 and 0 |          0 and 0 |

This is a single pair. First view overlaps other phases. The measurements
exclude the shell, decoder, headers and external network. See
[release sizes](../release-sizes.md) for the private listing's pack and
direct-module estimates and the treatment of unavailable source inventory.

## Reproduction and scope

All segments ran the unchanged `test/play-catalog.mjs` gate at
`6100d311397ef37015fa6b202e7a3993b7d63607`. The first segment built
at `80f515366c470a27344cbec7e22764a9c6fb6e32`. The two app source
changes between those revisions were outside that segment. The other
three built at the gate revision. The jobs used Node 24.13, the pinned
Roc nightly, Zig 0.16 and Binaryen 125.

| Fleet run                                                                                 |    Apps |     Saves | Button presses |   Forms |
| ----------------------------------------------------------------------------------------- | ------: | --------: | -------------: | ------: |
| [Release regressions](https://github.com/developing-today/fleet/actions/runs/52232956507) |      15 |       270 |            231 |       6 |
| [A](https://github.com/developing-today/fleet/actions/runs/52236047807)                   |     122 |     2,178 |          4,897 |      70 |
| [B](https://github.com/developing-today/fleet/actions/runs/52236047801)                   |     122 |     2,196 |          2,749 |      97 |
| [C](https://github.com/developing-today/fleet/actions/runs/52236047914)                   |     122 |     2,196 |          4,087 |      71 |
| **Total**                                                                                 | **381** | **6,840** |     **11,964** | **244** |

The first segment comprised cal-shared, checklist, core-graph, dockyard-dash,
fifteen-puzzle, guildhall-frontier, irc, night-ferryman, obsidian,
ohms-led-divider, qotd, rain-diver, ribbon-rush, tide-lines and
tyre-size-compare. The rest were distributed round-robin by sorted ID.

For each entry, check the SHA-256 against the stage before counting its
file length. Use Node's `gzipSync(bytes, { level: 9 })` for the separate
compressed length and `functionWeight(bytes).weight` from the catalog
gate. The UTF-8 TSV has no header. Its fields are ID, version, SHA-256,
raw bytes, gzip bytes and maximum function weight. Sort entire rows by
byte value and end each with LF. The file's SHA-256 is
`547ce7014446c79b6c686399bfca2f3b72a2de3abecad8ea8f0dbe9125f33e57`.

### Check static metering coverage on a prepared release

Run in Fleet from `pkgs/id-explorer` with the trusted player directory
that holds the staged catalog and its modules.

```sh
ID_OWNED_PLAYER=built/try/player node test/browser-metering.mjs
```

The check matches each digest, passes the original bytes through the
restricted instrumenter and validates the result without instantiating
a guest. Refusals fail the run and identify affected entries. The size
and compiler work ceilings still apply. This is separate from executing
the reviewed app, checking its admission record and measuring actual fuel.
An older public deployment can contain different builds under the same
app version. Compare exact digests before reusing any measurements.

## Fleet Schedule & CI References

Automated browser verification and nightly E2E schedules for `pkgs/id-explorer` are tracked in the central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-browser-tests.yml](../../../../.github/workflows/id-browser-tests.yml) — scheduled daily at `23 7 * * *` (UTC).
- [id-e2e-nightly.yml](../../../../.github/workflows/id-e2e-nightly.yml) — scheduled daily at `23 7 * * *` (UTC).
