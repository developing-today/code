# Queue-read profile — #13894

**Lane:** `oc-code-01` · **Date:** 2026-12-16 · **Purpose:** fresh read-path baseline for the queue-latency criterion, before any broker or service change.

## Measurement

From the current OpenChamber lane seat, five paired reads of the same live queue row (`#28206`) were alternated to reduce ordering bias:

| Command                                                               |                 Samples (ms) |      Median |        Range |
| --------------------------------------------------------------------- | ---------------------------: | ----------: | -----------: |
| `fleet queue show 28206`                                              | 2573, 2296, 2250, 1812, 1816 | **2250 ms** | 1812–2573 ms |
| `fleet queue list --queue repo-health-code-pilot --task 28206 --json` |   696, 1041, 1483, 1544, 672 | **1041 ms** |  672–1544 ms |

All ten invocations exited 0. At this read, `/proc/loadavg` was `9.47 9.75 9.20`. The installed Fleet binary reported `0.1.0-dev+gd8d6166` (source rev `d8d6166889f7eefc0207eb6e5299ef49972ee8af`). `fleet shell targets` reported laptop and Codespace unreachable and selected the local seat, so this is **not** a laptop-side measurement.

Raw sample rows and the environment snapshot are in [`samples.json`](samples.json). The exact measurement command was a Python 3 one-off using `time.perf_counter()` around each read-only command, alternating order for five pairs, with a 45-second per-invocation timeout:

```bash
python3 -I -c '
import subprocess, time, statistics

task = "28206"
commands = {
    "show": ["fleet", "queue", "show", task],
    "list": ["fleet", "queue", "list", "--queue", "repo-health-code-pilot", "--task", task, "--json"],
}
samples = {name: [] for name in commands}
print("loadavg", open("/proc/loadavg").read().split()[:3])
for index in range(5):
    order = ("show", "list") if index % 2 == 0 else ("list", "show")
    for name in order:
        started = time.perf_counter()
        result = subprocess.run(commands[name], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, timeout=45)
        elapsed_ms = round((time.perf_counter() - started) * 1000)
        samples[name].append(elapsed_ms)
        print(index + 1, name, "rc", result.returncode, "ms", elapsed_ms, "err", result.stderr[:100].replace("\n", " "))
for name, values in samples.items():
    print(name, "n", len(values), "median_ms", round(statistics.median(values)), "min_ms", min(values), "max_ms", max(values))
'
```

No build, write, or service change was made.

## Interpretation and limits

- On this seat, the fresh `show` median is below the issue's historical 8–28 second queue-list band and the 2026-12-07 30.97-second queue-show measurement. The scoped list median is also below that band.
- This does **not** establish a fix or satisfy the comparable-under-load criterion: the recorded high-latency run was measured from a different seat/route and at different load. The laptop was unavailable to this session, and this sample's load average was about 9.5. Do not compare the medians as a before/after causal result.
- `show` remains about 2.16× the matched scoped list median. This measurement does not attribute that difference to broker, history, note, or transport phases. It identifies the next useful measurement: repeat the same paired workload from a reachable laptop and from the sandbox route under a recorded load, then attribute broker calls before proposing a code/service change.

**Disposition:** measurement slice only. #13894 remains open; no acceptance item is marked complete and no performance improvement is claimed.

## Reproduction command

The exact task-scoped command form was:

```bash
fleet queue show 28206
fleet queue list --queue repo-health-code-pilot --task 28206 --json
```

The five alternating pairs, exit codes, durations, load average and Fleet binary revision are preserved in `samples.json`.
