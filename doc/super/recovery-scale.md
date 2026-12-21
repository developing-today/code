# Super recovery and graph measurements

19 December 2026 · [Epic #27657](https://github.com/developing-today/code/issues/27657) · [Phone acceptance](phone.md) · [Overall ledger](status.md)

[PR #28141](https://github.com/developing-today/code/pull/28141) merged at 077f74dd87b8, including [#28148](https://github.com/developing-today/code/pull/28148). [Post-merge Fleet run](https://github.com/developing-today-forks/fleet/actions/runs/50485436148) passed 435 checks, then the browser scenarios. The historical ledger remains a separate assessment.

## Returning to reception

- **P6 and P7 passed in Chromium.** A held touch reached the pressed tile as the notice changed height. The directory offered 29 walks. Manual steering canceled the approach. Touch coverage includes 320, 390 and 740 px.
- **P8 passed for two guests.** One chair went to one guest and transferred after standing. The route journal replayed the seated pose and the nearby view retained the tap setting. Cross-device private archive restoration remains open under #27943.
- **P9 verified a real disconnect in isolation.** [The previous worker](https://github.com/dezren39/fleet/actions/runs/50486325456) retained a playable hotel after a bad update. The replacement took over only after the old tab closed. [A control experiment](https://github.com/developing-today-forks/fleet/actions/runs/50486652723) showed why setting the page offline alone is insufficient. Chromium's service worker still fetched a malformed module when the origin remained reachable. That scenario failed. #28175 tracks this distinction.
- **P10 passed.** On rejection of a disputed crossing, staying offline retained the draft and displayed a send failure without publishing. Returning online restored the acknowledged checkpoint and discarded provisional changes.

Run the [upgrade check](bench/shell-upgrade.mjs) from pkgs/id-explorer on Fleet with Playwright, esbuild and CHROME_BIN. It simulates two cache generations using the current worker and disconnects the origin socket as well as the page. It rejects a status-200 HTML module during installation, tests an online malformed response, launches the preserved snapshot and retries the upgrade. It does not test a physical device or guarantee that an online server returns valid modules.

```sh
node ../../doc/super/bench/shell-upgrade.mjs
```

For the public guest check, keep the existing allowlist and block network requests at the context router as soon as the phone goes offline. This also denies service worker fetches in Chromium. Use a disposable copy of the probe on Fleet.

```sh
sed '/const request=route.request(), url=/a\    if(probe.goingOffline)return route.abort("internetdisconnected")' super/release-smoke.mjs >super/disconnected.mjs
node super/disconnected.mjs
```

## Storage and latency

All storage numbers below are local fixtures on Fleet. No Cloudflare traffic, billing limit or physical phone performance is inferred. These workloads differ from the homogeneous property tests in [verification.md](verification.md).

| Compact M2c case                                                                                |   Stored bytes | Recent feed p50 / p95 / p99 (ms) | Other reads p99 (ms)                                     |
| ----------------------------------------------------------------------------------------------- | -------------: | -------------------------------- | -------------------------------------------------------- |
| [One SQLite file](https://github.com/dezren39/fleet/actions/runs/50485410359), 100,050,000 rows | 18,416,263,168 | 0.3893 / 7.8800 / 125.2473       | Forum 0.3755, mine 0.0947, target 0.7661, one hop 0.0505 |
| [Ten files](https://github.com/dezren39/fleet/actions/runs/50486299269), 10M each               | 17,697,464,320 | 1.6191 / 3.7917 / 128.8484       | Single-shard room 0.5125                                 |

The single file exceeds the benchmark's 10 GB per-file budget. All ten shards fit at an average 1.648 GiB each. Both recent feeds exceeded 100 ms at p99. No two-hop or full-text results were collected at this size. Reproduce on Fleet with Node 24 from pkgs/id-explorer and enough local space for data and temporary indexes.

```sh
node test/graph-scale-bench.mjs --tiers 100000000 --compact-all --samples 200 --skip-media --skip-tiny --skip-sharded-100m --skip-churn
node test/graph-scale-bench.mjs --tiers 10000000 --shards 10 --compact-all --samples 200 --skip-media --skip-tiny --skip-churn
```

#28168 tracks the 1B-row experiment. Capture cold seeks separately, try a narrow preordered head per feed, and bound the merge by cursor and per-shard lookahead. Target under 10 ms then 1 ms. Keep each shard below its budget with room for compaction. Compare 100 × 10M to 1B in a single file on a suitably sized local host. At 184.1 bytes per row the latter needs roughly 185 GB before scratch space.

[Paired D1 replay](https://github.com/developing-today-forks/fleet/actions/runs/50484528827) used Miniflare and 8,500 existing hashes. Across 20 alternating repeats per variant after two warmups, reducing 190 selects to two brought the median from 800.18 to 97.27 ms and p95 from 852.80 to 117.68 ms. [At 85,000 hashes](https://github.com/developing-today-forks/fleet/actions/runs/50485059326), 17 selects took part in a 995 ms replay. Initial mixed insertion took 8.617 seconds. [Fresh 10k objects](https://github.com/dezren39/fleet/actions/runs/50484500653) took 426 ms versus [410 ms](https://github.com/developing-today-forks/fleet/actions/runs/50484302037) on a different CPU. No fresh-insert speedup is established. #27913 tracks contention and write costs.

The [10,560 MiB graph stream](https://github.com/developing-today-forks/fleet/actions/runs/50485667162) used 42,240 chunks and a disk-backed R2 adapter. Write and read rates were 44.28 and 46.35 MiB/s. Process RSS grew 274.07 MiB. The 40-byte read p95 was 12.99 ms across 16 samples. This exercised the direct graph helper only. The HTTP upload path caps a single upload at 2 GiB and separately limits verification parts. #28171 tracks paged metadata, backpressure, verified multipart uploads and the 105,600 MiB test.
