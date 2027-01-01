# CI-watch tracker reconcile (`ci-watch-reconcile`)

Closes the loop the CI watch cannot close itself.

## The gap

The fleet's CI watch files one tracking issue per failing workflow per
round — title `main CI failure: <workflow> (run <id>)`, label
`source/ci-watch`. It knows how to _file_, never how to _retire_.

When a single upstream outage makes many workflows fail at once, the
watch files dozens of trackers. On 2026-12-30 one pm-dispatch HTTP 530
outage (Cloudflare error 1033 — the dispatch tunnel origin unreachable)
filed 30+ trackers, each naming a different workflow and each really the
same root cause. On 2027-01-01, 18 of them were still open describing
workflows that had been green for hours or days, burying the trackers
that were still real (`#35484` opencode-config-guard, `#35489`
atlas-search, `#35491` scripts-test, `#35498` pm-service deploy,
`#35514` id-explorer deploy, and others).

## What this probe does

`reconcile.py` reads the open `source/ci-watch` trackers and, for each,
the same workflow's recent completed runs on the default branch. A
tracker is **stale** when:

1. the title parses as the watch's filing format, and
2. the cited failure run is inside the fetched run window (so the
   title's workflow name is verified against real run history), and
3. at least `--min-green` (default 1) consecutive newest completed
   default-branch runs, all newer than the cited failure run, are green.

A stale tracker is commented with the superseding green run and closed
with `--reason completed`. Closing re-arms the watch: its contract is
one open tracker per live breakage, so a recovered tracker is retired by
closing it, and a returning breakage files a fresh one.

Everything else is left alone deliberately:

| verdict           | meaning                                                                                    |
| ----------------- | ------------------------------------------------------------------------------------------ |
| `still-red`       | a newer run exists and is not green, or the green streak is too short                      |
| `no-newer-run`    | the cited run is the newest completed run; nothing proves recovery                         |
| `unverified-name` | the cited run is not in the fetch window, or the title does not map to one active workflow |
| `unparsed-title`  | not the watch's filing format; not ours to touch                                           |
| `protected-label` | carries `main-broken`, `dispatch/remediate`, or a human hold                               |
| `probe-error`     | a `gh` read failed; the pass carries on                                                    |

## Usage

```bash
# observe-only (default): print verdicts, write nothing
CI_WATCH_GH="fleet gh" python3 -I reconcile.py

# close the stale trackers
CI_WATCH_GH="fleet gh" python3 -I reconcile.py --apply --report report.json

# offline decision path over a fixture (never writes, even with --apply)
python3 -I reconcile.py --fixture fixture.json
```

| flag          | default                 | meaning                                                    |
| ------------- | ----------------------- | ---------------------------------------------------------- |
| `--apply`     | off                     | comment on and close stale trackers                        |
| `--repo`      | `developing-today/code` | repeatable repository list                                 |
| `--label`     | `source/ci-watch`       | tracker label                                              |
| `--limit`     | 200                     | maximum open trackers read                                 |
| `--min-green` | 1                       | consecutive green runs required after the failure          |
| `--history`   | 20                      | runs fetched per workflow; the cited run must be inside it |
| `--branch`    | `main`                  | branch whose runs decide recovery                          |
| `--report`    | none                    | write JSON verdicts here                                   |
| `--now`       | none                    | ISO-8601 reference time, validated, informational          |
| `--fixture`   | none                    | JSON inputs replacing every GitHub read                    |

Exit status is 0 unless an `--apply` write failed (then 1).

Dependabot update titles name the package-manager job (for example,
`npm_and_yarn in /pkgs/id/nav-worker for ws - Update #1840454386`), not the
workflow. The reconciler resolves that title shape to the active
`Dependabot Updates` workflow and verifies the cited run against its history.

## Wiring

This probe is safe to run standalone on any cadence. The intended wiring
is a sibling step of the _fleet main-ci watch_ (the failure-filing job),
whose definition lives outside this repository (documented the same way
as `scripts/fleet/ci-silence`): the filing step runs first, then
`reconcile.py --apply`, so a pass that recovers a workflow also retires
the trackers the previous pass filed for it.

## Tests

```bash
python3 -I -m unittest discover -s scripts/fleet/ci-watch-reconcile -p 'test_reconcile.py' -v
```

26 cases, all naming their oracle: the fleet's one-tracker-per-live-breakage
contract. Each verdict row of the table above has at least one case, plus
the CLI contract (unknown flag is a usage error, fixture mode never
writes, `--report` shape).
