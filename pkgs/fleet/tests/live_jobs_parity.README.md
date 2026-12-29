# Read-only jobs observation (#16088)

Opt-in only, against a reachable configured laptop-agent. This does not select,
route, enable, or retire an implementation. Use an explicitly built candidate
binary and the independent frozen Python implementation, **not** `laptop-agent.py`
(the selector). The harness verifies the frozen implementation's SHA-256 against
this checkout and records both input hashes and whether they changed.

```sh
python3 -I pkgs/fleet/tests/live_jobs_parity.py \
  --fleet /absolute/path/to/candidate-fleet \
  --legacy "$PWD/pkgs/fleet/laptop-agent-legacy.py" \
  --output-dir /absolute/path/to/new-jobs-evidence --timeout 60
```

The evidence directory must not exist. All CLI arguments are validated before
filesystem access or subprocesses. Only candidate `--version`, `capabilities`,
and `laptop-agent jobs`, and frozen legacy `jobs` are invoked; no job is launched,
polled, or killed. These are read-only CLI requests, although underlying clients
may maintain their usual transport/cache state. Credentials and endpoint
configuration come from the operator's normal environment. Review evidence
before publishing: job listings may contain sensitive command information.

`report.json` records exact argv, timestamps, exit status (null on timeout or
launch failure), raw stdout/stderr file paths, and separate comparisons:

- `semantic_json`: successful valid jobs objects structurally match (object key
  order ignored, array order retained).
- `byte_parity`: exact stdout **and** stderr **and** exit-status equality. Individual
  stream/status equality fields explain failures. Identical nonzero exits are
  not a successful jobs observation.
- `outcome`: passed only when both comparisons pass, both metadata commands exit
  successfully, and executable hashes remain unchanged. Failed comparisons yield
  exit 1; unavailable/incomplete evidence yields exit 2; passed yields exit 0.

Legacy jobs is observed before and after the candidate. If these JSON snapshots
differ, the bracket is unstable and the comparisons become unverified. Even a
stable bracket is **not atomic**: concurrent work may change the candidate's
snapshot and change back. A failed comparison records a mismatch, not proof of a
regression. Formatting-only differences can pass semantic comparison but fail
byte parity; no full parity claim follows from either result.

Timeouts/launch failures remain unverified with partial raw output preserved.
Nonzero exits cannot verify semantic equality; invalid JSON on successful exits
fails semantic comparison. Metadata failure or changed executable provenance
prevents overall success. Lifecycle (`exec`, detach, poll, kill), remote fetch,
transport/fallback behavior, live-state consistency, and cutover remain unverified.
The hermetic test's named oracles use deterministic fake executables, not a live
endpoint; passing those tests is not live jobs parity evidence.

Focused remote test command: `python3 -I pkgs/fleet/tests/test_live_jobs_parity.py`.

## Scheduled verification & fleet registry

- **Opt-in vs. scheduled CI:** `live_jobs_parity.py` is strictly opt-in and does not run on a schedule. For scheduled `pkgs/fleet` Rust workspace tests, see [`.github/workflows/fleet-rust-tests.yml`](../../../.github/workflows/fleet-rust-tests.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, `60 min` timeout).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
