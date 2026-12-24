# mcpx Rust pilot — provisional local measurement (#13669)

**Not a final acceptance result or production recommendation.** The pilot
remains in draft. These measurements used unoptimized Rust debug binaries
on a shared local machine, not a controlled release comparison. The
HTTP-only workload and normalization of embedded JSON text also need to
be reconciled with the definition's transport and exact-equivalence contract.

## Recorded run

Raw data: [`measurement.json`](measurement.json), the second local run.
The earlier prose quoted a different first run; the values below supersede
that summary and agree with the raw JSON.

- Workload: `pkgs/mcpx/scripts/rust-pilot/workload-v1.json`
- Workload SHA-256: `ebdb59e9beb347ad5cb1ec4a22e748f61e10ab7de6ea6f7f0e1236a79061bdab`
- Harness/pilot commit: `020394e81533ce58aa1afc708ef28dae6fb5fdd6`
- 500 warm-up and 10,000 measured requests at 1, 10 and 50 clients.
- Reported Rust/Go throughput at 50 clients: **0.860×**.
- Reported tool-call p99 improvement: **3.26%**.
- Reported peak RSS ratio: **0.678×**.

The script classified this run as `reject` under its threshold function.
That classification is **provisional**, not the final design decision:
release optimization, transport coverage and equivalence must be verified
before applying the pre-registered thresholds as acceptance evidence.

The raw report's `go_mcpserver_source_commit` was calculated as the merge
base with `origin/main`, not the actual built checkout. That field is not
reliable provenance for this run; the committed harness SHA above is the
checkout identity. The replay now defaults to reporting its actual HEAD.

## Remote verification

- `dezren39/fleet#47547405627` passed the unit tests but failed locating the
  Rust binary because Fleet sets `CARGO_TARGET_DIR`.
- `dezren39/fleet#47547924039` passed Go tests, Rust tests, six Python tests
  and the 20-case normalized response check. Its full workload reached
  report generation, then failed because the shallow checkout had no
  `origin/main` merge base. No successful remote benchmark report exists.

Neither skipped PR checks nor failed remote runs are claimed as acceptance.
No production cutover or full mcpx rewrite is authorized by this pilot.
