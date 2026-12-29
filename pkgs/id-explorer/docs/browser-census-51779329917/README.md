# Browser module sizes on Launchpad release 51779329917

The [December 25 release](https://github.com/developing-today/code/actions/runs/51779329917)
at `7d4ac7130f8f4afbe83d0258c9eeb101b91d4984` staged 378 distinct app IDs
with 378 distinct WebAssembly digests. The five apps using the development
backend account for 48,866,354 bytes, or 26.205% of the total.

This snapshot for [#32444](https://github.com/developing-today/code/issues/32444)
measures final compiled module bytes on one server. It excludes source code,
compression, shared player assets, boot packs and graph traffic. A player
downloads a subset. The thresholds below are descriptive and leave admission
checks, exception policy and runtime limits unchanged.

| Set                               | Modules |       Bytes | Median bytes |     p90 |     p95 |       p99 |
| --------------------------------- | ------: | ----------: | -----------: | ------: | ------: | --------: |
| Eight build shards                |     377 | 186,298,688 |      312,995 | 583,627 | 885,420 | 3,407,562 |
| Full catalog including Notes Wall |     378 | 186,476,629 |    312,963.5 | 583,627 | 885,420 | 3,407,562 |

The two sets have the same counts above each threshold because Notes Wall
is only 177,941 bytes. Counts are cumulative and strictly greater than the
threshold. The median averages the middle pair for an even count. Percentiles
use nearest rank.

| Threshold     | Decimal, 1 kB = 1,000 bytes | Binary, 1 KiB = 1,024 bytes |
| ------------- | --------------------------: | --------------------------: |
| 400 kB or KiB |                         132 |                         126 |
| 500 kB or KiB |                          74 |                          67 |
| 750 kB or KiB |                          20 |                          20 |
| 1 MB or MiB   |                          14 |                          14 |
| 5 MB or MiB   |                           3 |                           3 |

## Why five apps still use the development backend

The [release build script](https://github.com/developing-today/code/blob/7d4ac7130f8f4afbe83d0258c9eeb101b91d4984/pkgs/id/scripts/build-midway.sh)
selects `--opt=dev` and targeted Binaryen passes for these web guests.
The reasons are recorded historical blockers. No new normal-backend build was
performed for this census. All five final sizes were below their existing
per-app build budgets.

| App              |      Bytes | Budget bytes | Reason for the exception                                                                                                                                                                                                                                                          |
| ---------------- | ---------: | -----------: | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Bloodline Ascent | 21,554,316 |   25,362,432 | The pinned LLVM compiler repeatedly segfaulted in [#29477](https://github.com/developing-today/code/pull/29477).                                                                                                                                                                  |
| Abyss Ledger     | 16,972,413 |   17,301,504 | [#28909](https://github.com/developing-today/code/issues/28909) measured a 31m57s compile. [#29396](https://github.com/developing-today/code/pull/29396) recorded an 8,458,608-byte link requirement versus 8,454,144 configured and switched to the large-guest path with 9 MiB. |
| Deck Delver      |  6,046,643 |    6,422,528 | Compilation exceeded 60 minutes in [#29065](https://github.com/developing-today/code/pull/29065).                                                                                                                                                                                 |
| Star Sector BBS  |  3,407,562 |    3,801,088 | The prior browser build exhausted the remaining job time in [#29065](https://github.com/developing-today/code/pull/29065).                                                                                                                                                        |
| Chomper Maze     |    885,420 |      983,040 | Two runners stopped after code generation in [#29065](https://github.com/developing-today/code/pull/29065). Full optimization encountered two functions larger than 1.7 MiB.                                                                                                      |

## Provenance and reproduction

[modules.tsv](modules.tsv) joins the 377 final `WASM size budget` log entries
from the eight successful browser jobs with the published catalog's app IDs,
versions and SHA-256 values. Each row names the job ID from the release run.
The [asset job](https://github.com/developing-today/code/actions/runs/51779329917/job/160090250702)
built Notes Wall separately and reported 409 launches, 19 scripts, 378 modules
and two services. The separate row uses its published module length and
leaves the shard budget empty.

[Fleet 52183194789](https://github.com/developing-today/fleet/actions/runs/52183194789)
read `/version` before and after `/try/player/catalog.json` on
`id-launchpad.developing-today.workers.dev` at 2026-12-27 23:05:53 UTC.
The decoded catalog SHA-256 was
`1671f697adc5d003ae50970abfe0042407f563b3ebb23b1a9d5a49faf6ba4184`.
Between 23:07:55 and 23:08:01 UTC the same runner confirmed the version
again and checked the five development builds and Notes Wall against
`/try/player/apps/<id>-web.wasm` using identity encoding. Each of the six
digests matched. The remaining 372 rows use release logs and catalog digests.
Future releases can replace these URLs.

Run this Python 3 script from this directory to verify the frozen data and
recompute the measurements without a build or a live service.

```python
import csv
import hashlib
import math
import statistics
from pathlib import Path

with Path('modules.tsv').open(encoding='utf-8') as f:
    rows = list(csv.DictReader(f, delimiter='\t'))
assert len(rows) == len({r['id'] for r in rows}) == 378
assert len({r['wasmSha256'] for r in rows}) == 378
assert [r['id'] for r in rows if r['shard'] == 'separate'] == ['notes-wall']
shards = [r for r in rows if r['shard'] != 'separate']
assert len(shards) == 377 and {r['shard'] for r in shards} == set('01234567')
assert all(0 < int(r['bytes']) <= int(r['budget_bytes']) for r in shards)
canonical = ''.join(f"{r['id']}\t{r['bytes']}\t{r['wasmSha256']}\n" for r in rows)
assert hashlib.sha256(canonical.encode()).hexdigest() == (
    '6b1d46c87a03eb083160e732aafb26160fafa28a450cac8e491d554d1dd324de'
)
for name, group in [('shards', shards), ('catalog', rows)]:
    sizes = sorted(int(r['bytes']) for r in group)
    print(name, len(group), sum(sizes), statistics.median(sizes))
    print('p90 p95 p99', [sizes[math.ceil(q*len(sizes))-1] for q in (.90,.95,.99)])
    for unit in (1000, 1024):
        print(unit, [sum(n > bound*unit for n in sizes) for bound in (400,500,750)])
    print('over 1 MB, 5 MB', [sum(n > b for n in sizes) for b in (1000000,5000000)])
dev = {'abyss-ledger', 'bloodline-ascent', 'chomper-maze', 'deck-delver', 'star-sector-bbs'}
assert len([r for r in rows if r['id'] in dev]) == 5
total = sum(int(r['bytes']) for r in rows)
large = sum(int(r['bytes']) for r in rows if r['id'] in dev)
print('five dev modules', large, round(large*100/total, 3))
```
