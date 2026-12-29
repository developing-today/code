# Fixtures — Gate A reference data

`embed-probes.json` is the recorded output of the production Python
corpus pipeline for a fixed probe set. The `atlas-embed` crate's
Gate A test (`crates/atlas-embed/tests/gate_a.rs`) must reproduce it
**bit-identically**: token ids equal, output vectors delta 0.0,
embedded singly and in one fixed mixed batch. Provenance (model
revision, file hashes, runtime version, thread counts, padding and
pooling semantics) is recorded inside the JSON itself.

## DNS source retrieval fixture (code#2469)

`dns-search-corpus.sql` and `dns-search-spec.json` are a small,
isolated synthetic fixture for the `atlas-core` vector-search path.
`dns_config_source_is_retrievable_by_vector_search_fixture` proves
that a DNS-record query returns a result titled
`infra/dns/dns_config.yaml` containing the known MX record. Its fixed
toy vectors exercise retrieval plumbing only; they are **not** a
production embedding-quality or production-corpus claim.

The production Atlas corpus is maintained outside this repository by
the local corpus pipeline. First-pass ingestion of code-repository
documents is tracked separately by code#6025; that work remains gated
on its corpus-ingestion prerequisites. Do not add this source to the
personal conversation corpus or claim production ingestion from this
fixture alone.

Bit-identity is a **version-matched** claim (code#6663): the gate
must load the ONNX Runtime version named in the provenance
(1.31.1, the atlas venv build). A different runtime — e.g.
nixpkgs' 1.27.1 — produces ~1e-7 deltas on most components of
every probe from kernel/fusion differences alone; the gate
detects that case and fails as NOT APPLICABLE rather than
reporting a parity verdict. (The packaged nix closure is not a
different runtime: it carries the vendored 1.31.1 build,
code#6765.) Align the runtime or re-record the fixtures (below) —
never read cross-version deltas as parity evidence.

## Laptop regression runner (#5350)

The model test remains ignored in ordinary Actions: inference is laptop-only.
Actions runs `tests/test_gate_a_runner.py` to check the runner's fail-closed
contract without a model, compiler, credentials, or network. No new timer is
installed; invoke the actual regression ceremony explicitly on the laptop:

```sh
fleet shell --target laptop --cwd <LAPTOP_WORKTREE> --build -- \
  nix develop path:./pkgs/atlas-search#gate-a --command \
  python3 -I pkgs/atlas-search/tools/run_gate_a.py --laptop
```

`--build` takes the Fleet build lock. The Nix shell supplies the pinned Rust
compiler and vendored ONNX Runtime; the runner refuses missing, unknown, or
mismatched runtime versions. Model files are reused only after SHA256 checks,
otherwise downloaded from the fixture's pinned HF revision, verified in unique
staging files, then atomically promoted. Defaults match `fetch-model`'s state
directory; `--model-dir PATH` and `--ort-lib PATH` are explicit overrides.
This may build the runtime and download the ~1.2 GB model on a cold machine.
No production DB, service, token, corpus text, or generator is needed.

The oracle is **committed `embed-probes.json`**, never regenerated here. The
runner executes exactly `gate_a_bit_identity` with `--ignored --exact`, requires
one executed passing test, then flips one bit in a temporary copy of the first
expected single vector. The second run must fail specifically with `Gate A
FAILED — per-probe deltas`; a compile/load/version failure is not a successful
negative control. The copy is removed even on failure; tracked fixtures stay
untouched. Bit differences, including signed zero/NaN payloads, decide parity.
The final PASS means both controls completed, not that the runner merely started.
Same-version runtime builds can still differ numerically: any positive-control
failure remains a failed ceremony, never permission to loosen the oracle.

## Regenerating

`gen_fixtures.py` is the recorded, rerunnable generator — run it on
the laptop (amd-6), never the sandbox:

```sh
LD_LIBRARY_PATH=<x86-64 gcc lib>:<x86-64 zlib lib> \
  ~/atlas/v3-venv/bin/python gen_fixtures.py
```

It replicates `~/atlas/v3/embed_onnx.py` (the pipeline that embedded
the production corpus) exactly: fp32 `onnx/model.onnx`, CLS pooling,
L2 normalize, right-padding with token id 0 / attention mask 0. It
also prints a padding diagnostic — on this fp32 graph, pad id 0 vs
the fork sidecar's pad id 1 are bit-identical (masked positions
never reach the CLS row); the corpus pipeline's 0 is what's
recorded. Regenerate on any model revision bump, through this same
ceremony, and commit the result with the bump.

## Why corpus probes have no text here

Three probes (and the >512-token long probe) are real corpus chunks.
Their text is personal conversation content, so the fixture
references them by `corpus_chunk_id` (in `~/atlas/v3/corpus.db`) and
records the gate data — token ids + vectors — without copying the
text into this repo. The generator re-derives the text from
corpus.db on every run. The synthetic probes (the opencode#1554
spike texts, an empty string, a query-shaped sentence) carry their
text inline.

## Intentional parity deviation: topics/projects LIKE escaping (code#5375)

`core-expectations.json` records the production Python's topics/projects
filter as `l.topics LIKE ?` with param `%"<value>"%`. atlas-core
(`Filters::where_clause` / `Filters::session_clauses`) deliberately
deviates for Gate B (code#5356): the clause is `LIKE ? ESCAPE '\'` and the
pattern escapes `%`, `_`, `\` and the JSON-encoded form of `"`, so a value
matches only a JSON element exactly equal to it. For ordinary values the
params are identical to the recorded ones; `tests/parity.rs` normalizes the
`ESCAPE` suffix before comparing SQL text. The Python `Filters` is
unchanged and has the same wildcard bug; fixing it is a separate follow-up.

## Scheduled verification & fleet registry

- **Parity test workflow:** [`.github/workflows/atlas-search-pr.yml`](../../../.github/workflows/atlas-search-pr.yml) runs on a daily `17 7 * * *` (`07:17 UTC`) schedule and `workflow_dispatch` (`atlas-search` job, `30 min` timeout, running `cargo +1.99.1 test --manifest-path pkgs/atlas-search/Cargo.toml -p atlas-core --all-targets --features lancedb --locked`, which exercises `tests/parity.rs` against these fixtures).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
