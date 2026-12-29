# TigerBeetle: offline RTT mesh gate

This is a **partial readiness check for #2292**, not cluster provisioning or a
production-readiness verdict. It reads recorded measurements only: no cloud
calls, probes, or infrastructure changes. It does not replace the six-replica
rehearsal, recovery/failure drills, or operator review of raw measurement quality.

## Input contract (version 1)

Keep the original measurement artifacts. Export one UTF-8 JSON object with
**exactly** `sites` and `paths`; no comments, extra fields, duplicate JSON keys,
or nonfinite numbers are allowed.

- `sites`: exactly three distinct, nonempty, trimmed site-name strings. These
  names are an explicit inventory; the tool does not discover or resolve hosts.
- `paths`: exactly one record for each distinct ordered pair of inventory sites:
  `a -> b`, `a -> c`, `b -> a`, `b -> c`, `c -> a`, `c -> b` for sites a/b/c.
  Reverse directions are separate measurements, not inferred symmetry.
- Each record has exactly `source`, `destination`, `duration_seconds`, and
  `samples_ms`.
- `duration_seconds`: finite numeric elapsed observation interval, at least
  86,400 seconds **for each path**. Booleans are not numbers. This is a caller's
  declaration, not independently verified timing; retain timestamped raw logs
  to substantiate it. A long interval with two samples is not convincing
  coverage: choose a meaningful explicit minimum sample count for your cadence.
- `samples_ms`: array of attempted RTT observations in milliseconds. Each
  successful attempt is a finite nonnegative number; each lost/timed-out attempt
  is `null`. Include every attempted observation, including timeouts. Do not
  omit losses, replace losses with zero, pre-aggregate, or supply percentile
  summaries as raw samples. Empty/all-lost arrays never pass.

For example, **one synthetic record**, not a complete mesh or evidence:

```json
{
  "source": "a",
  "destination": "b",
  "duration_seconds": 86400,
  "samples_ms": [1, 2, 3, 4, null]
}
```

Wrap six independently recorded records in
`{"sites":["a","b","c"],"paths":[...]}`. Tests use only synthetic fixtures;
there are no real measurement artifacts in this slice.

## Run

From the repository root:

```sh
python3 infra/tigerbeetle/bin/validate_rtt_mesh.py \
  --input /path/to/recorded-rtt-mesh.json \
  --max-p95-ms 4 \
  --max-loss-fraction 0.01 \
  --min-successful-samples 86400
```

The numbers above are **illustrative operator policy**, not a vendor-backed
4 ms limit or approved production policy. The vendor's qualitative “few ms”
does not establish a numeric p95 threshold. Supply the explicit numeric RTT
budget appropriate to the design and record why it was chosen. No threshold or
sample-count defaults are provided.

All four options are required. `--key=value` and `--key value` are equivalent;
`-h`/`--help` is supported. Unknown flags, abbreviations, stray positionals,
missing values, and out-of-bounds policies fail before input is opened.
The RTT threshold must be finite and >= 0; loss fraction must be finite in
[0, 1]; minimum successful samples must be an integer >= 2.

## Report and decisions

Output is JSON, sorted by `(source, destination)` regardless of input ordering.
Each path includes duration, attempted/successful/lost sample counts, loss
fraction, nearest-rank p50/p95/p99, `passed`, and `failures`. For percentile q
and n successful observations, sort ascending and select 1-based rank
`ceil(q * n)`. Losses are excluded from RTT percentiles, but included in
`lost / attempted` loss. No-success percentiles and no-attempt loss are `null`.

A valid mesh passes only when every path has:

1. Declared duration >= 24 hours (structural validation).
2. Successful samples >= the explicit minimum.
3. p95 <= the explicit maximum RTT.
4. Loss fraction <= the explicit maximum loss.

Boundaries are inclusive; p50 and p99 are informational, not separate gates.
An empty path cannot pass even with maximum loss set to 1.

Exit codes:

- **0**: all six paths pass the supplied policy; JSON on stdout.
- **1**: valid schema but at least one policy gate fails; JSON still includes
  all six paths and reasons. Do not treat the existence of output as success.
- **2**: usage, file-read, JSON, or structural error (including insufficient
  declared duration); diagnostic on stderr, no passing report.

Preserve the raw input, command/policy rationale, stdout, stderr, and exit code
with the rehearsal evidence. A passing report cannot establish sample cadence,
clock accuracy, simultaneous observation windows, deployment identity, route
stability, timestamp authenticity, or genuine availability under load. Those
remain evidence/rehearsal obligations; a declaration alone is not measurement.

## Tests

No `.github/workflows/` workflow currently runs this suite (neither on a
nightly schedule nor via `workflow_dispatch`). Run locally — and wire into
remote CI/Actions (such as `.github/workflows/scripts-test.yml`, scheduled
`17 7 * * *` UTC + `workflow_dispatch` and cataloged in the
[fleet schedule registry](../../../doc/fleet-schedule-registry.md)) — with:

```sh
python3 -m unittest discover -s infra/tigerbeetle/tests -p 'test_*.py'
```

No third-party dependencies. Tests name the complete-directed-graph,
nearest-rank, inclusive-policy, and permutation-invariance oracles. The
missing-reverse-edge acceptance test verifies that healthy forward paths cannot
hide an absent reverse measurement.
