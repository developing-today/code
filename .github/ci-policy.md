# CI policy — automatic CI runs nightly on main, with named exceptions

Owner ruling, 2026-11-13: turn off push and PR triggers and required checks
that run CI except on main, with the narrow exceptions recorded below.
This supersedes the fast-PR-tier rules from #1779/#7089 and the November 8
PR-only guard dispositions.

## Nightly main CI (owner ruling, 2026-11-16)

With about 1,000 push runs queued and main CI roughly 15 hours behind,
Drew ruled to stop running CI on every commit to main. Every workflow
that ran on `push: branches: [main]` now runs on a nightly `schedule`
(07:17 UTC unless it already had its own nightly) plus `workflow_dispatch`.
Workflows that already had a nightly keep it and simply lose the push leg.
This section supersedes the push-to-main wording below wherever they
differ: "main push" venues are nightly venues, and post-merge evidence for
a commit is the next nightly run whose head contains it.

Deploys are not CI and keep their push trigger: `container-images` (image
publish), `mcpx docs` (GitHub Pages), `pm-console android` (the app's
release, on pushes that touch the app; owner's instruction of 2026-11-22
that the app is built and released by Actions without a person), and
`fleet-delivery` (the single automatic event-driven coalesced delivery
orchestrator for `main`, with `paths-ignore` for non-deployable docs and a
30-minute recovery `schedule` whose tiny `gate` job exits before allocating
build runners when idle; Refs #25896, #25899, #28188, #28189, #28190). Jobs that only ran on `push`
were widened to `schedule` where the nightly run must do the same work:
the id arm64 world-snapshot job, the mcpx `basic: test` job, the mcpx and
mcpx-conformance `ON_MAIN` recording, and the Go module tidy commit. To
check one commit sooner, dispatch the workflow by hand on main.

## Merge and verification

No automated PR check is a merge requirement. Reviewers verify the diff and
run relevant focused checks manually before merging. Passing main CI is
post-merge evidence, not a pre-merge gate. Do not wait for a PR check that no
longer runs. Do not auto-enable PR CI to satisfy historical policy text.

Main has no merge queue. Use direct merge commits under the repository's
worktree and review rules. Do not infer authorization to bypass protection.
The November 13 API audit found no rulesets and no required_status_checks
on main protection. Other protection flags were left unchanged.

## Host evaluation (nix-ci `host-eval`)

Decision recorded for #3039 (Drew's answer `host-eval-gate-3039`, applied
2026-11-13): the `host-eval` job in `nix-ci.yml` is **advisory only**. It is
not a required check, it gates no merge, and no merge-queue or
required-status-check route is to be built around it — the November 13 API
audit found no rulesets and no `required_status_checks` on main, and this
section supersedes the merge-queue-era text that once implied otherwise.

`nix-ci` itself runs on schedule (nightly) and `workflow_dispatch` only —
the full flake check, `host-eval` included, is a nightly/manual signal,
not a push or PR gate. The main-tier controls that carry the host-eval
signal instead are:

- the automatic `ci-fix` dispatch when `host-eval` fails
  (commit 43807e56f4, #705), which turns a red host evaluation into filed,
  routed fix work without blocking merges;
- `main-broken.yml`, the main broken watcher, which files or appends main
  breakages from failing main runs;
- the push-to-main suites in the agreement registry below, whose
  post-merge conclusions are the merge evidence for main.

A red `host-eval` therefore means "fix work is filed and routed", never
"main is gated".

## Trigger contract

- Automatic CI runs on a nightly `schedule`, not on push (2026-11-16 ruling
  above). Push triggers are restricted to main except for the two named
  non-main cases below.
- **Payment simulation (#32587, #32939, 2026-12-27).** The per-commit
  requirement applies to payment branches and main. `id-payment-fuzz.yml`
  runs on branch pushes touching the payments directory, the specific
  wallet, consent, purchase, storage, release and ledger entry points,
  their payment tests, or the simulation workflow and scripts. The agreement
  checker pins these paths individually (#32970). Always test the qualifying
  tip, merge commits and each payment revision. Skip a single-parent
  intermediate revision only after its exact GitHub commit response proves
  all changed paths, including prior names, unrelated (#32976). Keep any
  revision with missing, incomplete or ambiguous evidence. Limit metadata
  lookups to 256 calls or 90 seconds. The remaining revisions stay selected.
  For #32972, group the selected SHAs in order, up to eight per job and
  four concurrent jobs. Each revision has a separate checkout, test process,
  timing gates, named step and report artifact. A failed step stays red while
  its siblings finish. Reject an inconsistent or oversized push inventory
  instead of truncating the list at the 2,048-commit event boundary.
  Simulation has read-only access. Only a clean main
  job can propose failure corpus PRs. No PR events, tag runs, cancellation,
  auto-retries or automatic budget increases.
- `pull_request`, `pull_request_target`, PR review/comment, and `merge_group`
  triggers are forbidden except for the named app-roster and deploy check
  guards below. PR-only venues otherwise become manual-only, not new
  deployments on main.
- **Narrow exception — `id-docs.yml` app-roster freshness (#22627, 2026-12-12).**
  Its `pull_request` trigger is path-limited to app manifests, the generated
  roster, its generator/tests, and the workflow itself. It runs the existing
  docs and roster freshness checks before merge; it does not deploy. The
  agreement checker and workflow tests enforce this exception's file and path
  boundary. Other PR-derived triggers remain forbidden except the deploy check
  below.
- **Narrow exception — `deploy-flake-checks.yml` (#7322, #29500, 2026-12-23).**
  Its `pull_request` trigger is limited to `pkgs/deploy/**`, `lib/default.nix`,
  the `pm-aggregator` and `pm-projector` package definitions, and the workflow
  itself. It runs the `basic: deploy flake checks` job for the two deploy-list checks. This restores
  the missing suite signal without adding a required status check or a
  merge-queue trigger; the agreement checker enforces the workflow and path
  boundary.
- **App-manifest validation decision (#27652, 2026-12-23):**
  `app_manifest::tests` remains in the manual ID smoke check, not the id-docs
  PR exception. It tests the `id-cli` parser rather than generated roster
  freshness, so keep it in `.github/scripts/id-smoke-check.sh cli` and the
  nightly/manual `id-check.yml`; do not add it to the `id-docs.yml`
  `pull_request` paths or job. The #22627 exception remains limited to the
  generator, roster and freshness checks.
- Tag-push triggers are disabled, including `goreleaser` and `mcpx-release`.
  Their manual snapshot runs remain; automatic tag publication no longer runs.
- Existing schedules, workflow_dispatch inputs, release-published collectors,
  issue-label handoffs and reusable workflow_call contracts remain unchanged.
  A manual dispatch may explicitly select a non-main ref; that is deliberate,
  not automatic push/PR CI. Schedules use GitHub's default-branch behavior.
- `main-broken` keeps its `workflow_run` filter `branches: [main]`; no
  completion from an unrelated branch triggers that chain. Its main-failure
  monitoring and schedule/manual entrypoints remain.
- **Sanctioned exception — `rebuild-flake-lock`** (#12520; recorded
  2026-12-01 via #17965). This workflow is automation, not CI: it is the
  receiving half of the laptop repo-keeper handoff — on a push to
  `rebuild/**` it opens a pull request to main and merges it itself when
  the diff is flake.lock alone. The branch push is its input mechanism,
  so its `push` trigger on `branches: [rebuild/**]` is sanctioned here
  and excepted by name in `check-ci-policy-agreement.sh`. It runs no
  test CI, and is independent of the payment gate above.
- **Conformance pass, 2026-12-01 (#17965).** The `pull_request` legs
  that had accumulated on eleven test/deploy workflows
  (atlas-search-python-tests, d1-gateway-deploy,
  desktop-commander-worker-tests, fleet-python-tests,
  fleet-queue-backup-tests, fleet-search-parity-guard,
  laptop-agent-tests, mcpx-worker-tests, pm-cloudflare-config,
  queue-backup-tests, transport-adapter-schema) were removed to conform
  to this contract; each keeps its `push: branches: [main]` leg with
  its existing path filters (and `workflow_dispatch` where it already
  had one).
- **Conformance follow-up, 2026-12-01 (#18187).** The `pull_request`
  legs that 2fe68467cf had wired into the seven docs workflows
  (atlas-docs, code-book-docs, fleet-docs, id-docs, lab-docs,
  mcpx-docs, pm-docs) were removed on the same terms; each keeps its
  `push: branches: [main]` leg, its nightly schedule, and
  `workflow_dispatch`. With this, `check-ci-policy-agreement.sh`
  passes over the full workflow directory again.
- Do not change Actions enablement, runner/security settings, credentials or
  in-flight runs as part of this trigger policy.

## Cargo lockfile consistency

`.github/workflows/cargo-fresh-resolution.yml` has two separate jobs. The
`frozen-lockfile` job runs `cargo metadata --frozen` for each committed Rust
workspace lockfile: Cargo's `--frozen` means both `--locked` and `--offline`,
so the gate neither rewrites `Cargo.lock` nor resolves newer compatible
versions. The job first uses `cargo fetch --locked` to seed the exact locked
package sources on GitHub-hosted runners, then runs the gate with network
access disabled. A fully air-gapped runner must provide the matching Cargo
registry/index cache or vendor directory before running the same check; the
offline fixture test proves the gate itself works without network access.

When a manifest change intentionally needs a lock update, run the relevant
workspace command without `--locked` (for example,
`cargo check --manifest-path pkgs/id/Cargo.toml` after a dependency edit, or
`cargo update -p <package> --manifest-path <workspace>/Cargo.toml` for an
intentional version bump), inspect the `Cargo.lock` diff, and commit the
manifest and lock together. Do not run `cargo generate-lockfile` to satisfy
the frozen gate. The separate `fresh-resolution` job remains the weekly
SemVer/yank audit; it compares temporary re-resolutions and does not write
committed locks. This workflow remains weekly/manual-only under the repository's
no-PR-CI policy.

## Agreement registry

The existing guard/build registry remains checked by
`.github/scripts/check-ci-policy-agreement.sh`; its main-only trigger check
also scans the full workflow directory. Main and manual venues are explicit:

**Agreement contract (#7089).** For every workflow in the registry below,
three records must agree: the venue this policy assigns, the triggers the
workflow file declares, and the workflow's Actions enablement state. The
tier-to-trigger mapping lives in the checker's registry (a `main` venue
requires a push trigger on `branches: [main]`; a `manual` venue requires
`workflow_dispatch`), the checker enforces the policy and trigger legs, and
enablement is audited from the Actions API by the repo-health fleet on the
recurring cadence recorded under #6187. A disagreement in any leg is a
defect with exactly one recorded disposition — re-arm, fold, or retire —
never a state that persists by default.

| Workflow                  | Automatic venue                     | Manual |
| ------------------------- | ----------------------------------- | ------ |
| workflow-lint             | none                                | yes    |
| pm-console-android        | main push, path gated               | yes    |
| proxy-port-fallbacks      | none                                | yes    |
| fleet-search-parity-guard | main push, path gated               | yes    |
| fleet-rust-tests          | nightly schedule                    | yes    |
| pmo-contract-conformance  | nightly schedule                    | yes    |
| fleet-smoke               | main push, path gated               | yes    |
| opencode-config-guard     | nightly schedule                    | yes    |
| mcpx fix-test guard       | nightly schedule                    | yes    |
| production-line guard     | nightly schedule                    | yes    |
| root-status guard         | nightly schedule                    | yes    |
| go modules build          | nightly schedule                    | yes    |
| identity build            | nightly schedule                    | yes    |
| map build                 | nightly schedule                    | yes    |
| mcpx nix build            | nightly schedule                    | yes    |
| fleet-delivery            | main push, path gated; 30m fallback | yes    |

Other former PR venues retain their existing main/manual/nightly venues;
`deploy-flake-checks` runs on its narrow PR paths and remains manually
runnable. Historical `basic:` job names are retained for compatibility but
do not make a check a required PR status.
The legacy PR-only job conditions remain unreachable and may be cleaned up
separately; this change does not silently enable their publication behavior.

## Coverage and operations

`.github/test-suite-registry.json` remains the suite inventory. A venue being
configured does not prove a test ran: report passed, failed and not-run
separately. Preserve focused local tests, property/model-based invariants,
manual workflow dispatch and existing main/nightly coverage. Historical
PR-tier coverage promises are superseded, not represented as passing.

Concurrency, schedules (cataloged across all scheduled workflows in [`doc/fleet-schedule-registry.md`](../doc/fleet-schedule-registry.md), Surface 4), and main failure reporting are unchanged. Existing
cache fallbacks remain performance optimizations, not correctness verdicts.
The empty `.gitlab-ci.yml` defines no GitLab pipeline here; no cross-provider
settings or other repositories were changed.

## Nix cache backend (#13953 ask 2)

Decision (2026-11-24, queue task 23293): keep **Magic Nix Cache**
(`DeterminateSystems/magic-nix-cache-action`) as the CI nix cache backend.

Reasons:

- It is wired into every nix-building workflow already (46 uses across 29
  workflows on main as of 2026-12-22 at `65a4ce2`; 13 uses at the time of
  the 2026-11-24 decision);
  Cachix would need a new secret and a rewrite of each job with no measured
  gain for this repo's CI shape.
- The known failure (HTTP 418 throttling under load, #774) is handled by
  `fallback = true` in the nix-installer `extra-conf` of every workflow
  (PR #8946 for id; PR #14314 for mcpx), so a throttled substituter degrades
  to a source build instead of failing the job.
- GitHub's `actions/cache` is not a nix store cache and is not adopted here.

Revisit only if throttling reappears after the fallback lands: record the
run evidence on #13953 and file the migration as its own follow-on.

Update (2027-01-02, #36101): throttling reappeared across workflows —
GitHub's Actions cache backend returned HTTP 418 responses mid-build
(including `fleet-smoke` run `53038680501` and `id-e2e-nightly` run
`52954747917`), disabling the proxy substituter and stalling runners.
`DeterminateSystems/magic-nix-cache-action` has been retired from all
`.github/workflows/` files. Workflows now use the installer's standard
substituters with `fallback = true` set directly in `extra-conf`, and
heavy Nix builds (`id-check.yml`, `id-e2e-nightly.yml`, `fleet-smoke.yml`)
use `actions/cache`-backed local `file://` binary caches with explicit
`nix-cache-info` / `nix path-info` validation. An artifact download or
`actions/cache` hit alone cannot establish that a build succeeded.

## Release gate (#1782)

Tag-based publishing is fail-closed. Before GoReleaser or the mcpx release
workflow can build/publish, `.github/scripts/release-gate.sh` requires the
tag's commit to be the current `main` head and requires a completed
`success` verdict from every main-tier workflow listed in
`.github/workflows/main-broken.yml`'s `workflow_run.workflows` trigger,
judged by trigger class in `.github/scripts/release-gate.sh` (updated
2026-11-16 under the nightly main CI ruling; verified at `65a4ce2`):

- MCPX requires a successful push to main on the exact release SHA. Its
  path filters include the dated ID Phase 12 exit audit used by the release
  tool. Merge a fresh audit after the ID fixes so the candidate gets a
  push run. If main advances, check the new head again. A manual dispatch
  or an older green push cannot supply this evidence.
- Workflows eligible for a path fallback (`PATH_FILTERED_WORKFLOWS` is empty since
  2026-11-16; formerly `mcpx`, `mcpx conformance`, `mcpx nix build`,
  `go modules build`, `identity build`, `map build`, `id bench`): an
  exact-SHA push run when one exists, else the latest push-to-main run —
  a commit outside their paths legitimately never triggered them.
- Non-push workflows (`NON_PUSH_WORKFLOWS` — currently nine watched
  workflows: `nix ci`, `id`, `mcpx conformance`, `mcpx nix build`,
  `go modules build`, `identity build`, `map build`, `id bench`,
  `pm-console nightly`): the latest completed run on main, of any event,
  whose head SHA is the release SHA or an ancestor of it (decision on
  #1782, 2026-11-13, option (b) of issue note 6782949534). The MCPX test job
  pins its checkout to the event commit so a queued push cannot validate
  a later main revision.

The script keeps its watched-workflow lists in sync with
`main-broken.yml` and the workflow triggers explicitly; its
`--self-test` compares `WATCHED_WORKFLOWS` against
`main-broken.yml`'s `workflow_run.workflows` list (when that file is
present in the checkout) and fails when the two disagree; if a watched
workflow is renamed or its trigger class changes, update both in the
same change. The `workflow-lint.yml` `main-broken-contracts` job runs
`release-gate.sh --self-test`, so list drift fails CI. A failed,
cancelled, skipped, or in-progress verdict — or
a workflow with no qualifying runs at all — refuses the release. A tag
on a stale commit is refused even if its older runs were green. The
checks use the Actions API and require `actions: read` permission.
Residual risk: a path-filter gap (a commit that should have triggered
a watched workflow but did not) is judged on that workflow's older
run — keep path filters accurate.

`workflow_dispatch` remains a non-publishing snapshot path and does not
weaken the tag gate. There is no routine bypass input or secret switch.
For an exceptional hotfix where waiting for the normal main-tier run is
unacceptable, the override path is: get Drew's explicit approval recorded
on #1782; make a reviewed, temporary change to the gate scoped to the
exact full commit SHA and documented reason; release only that
current-main SHA; then remove the exception in a follow-up PR. Never
add a wildcard or a standing "skip gate" switch. The normal recovery
path for missing or red checks is to fix forward on main, wait for all
watched checks to succeed, and tag that green main head.

## Action pinning (2026-12-06, #20540)

Every external GitHub Action referenced from `.github/workflows/` or
`.github/actions/` is pinned to a full commit SHA, with the version it
resolves to recorded in a trailing comment:

```yaml
uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
```

One action name carries exactly one ref across the whole tree. Mutable
refs (`@v7`, `@v7.1.0`, `@main`, …) are not used for external actions:
a major tag can be re-pointed upstream, so a tag-pinned workflow does
not necessarily run the code this repo reviewed, and two forms of the
same action defeat Dependabot-style reconciliation. When bumping an
action, change the SHA and the version comment together, everywhere
that action appears.

Documented exceptions — the ref is not a version pin:

- `dtolnay/rust-toolchain@stable` / `@<version>`: the ref selects the
  Rust toolchain the action installs; it is an input, not a pin.
- Local path actions (`./.github/actions/…`, `./.pm-central/…`) and
  same-repo reusable-workflow refs: they resolve inside this repo, so
  no external code is fetched by ref.

## Check orchestrator runner placement (supersedes #34917 / #34932 / #37192)

Owner directive (2027-01-02, P0-7 / #37008, Requests #15 & #41): the GitHub App
check orchestrator (`.github/workflows/fleet-check-orchestrator.yml` +
`pkgs/github-ci/worker/src/checks_orchestrator.ts`) intentionally uses
**Blacksmith-first** placement with automatic GitHub-hosted fallback,
superseding the 2026-12-28 `#34917` / `#34932` disable and `#37192` regression:

- `developing-today/*` and `developing-today-forks/*` default to Blacksmith
  (`blacksmith-4vcpu-ubuntu-2404`) when `runner` is `auto` or unset.
- `dezren39/*` and all other owners default to GitHub-hosted (`ubuntu-24.04`).
- Explicit `runner=blacksmith` or `runner=github` overrides are honored.
- The `resolve` job in `fleet-check-orchestrator.yml` always runs statically on
  `ubuntu-24.04` so placement resolution cannot stall on Blacksmith capacity.
- Automatic fallback to `ubuntu-24.04` triggers in `checks_orchestrator.ts` on
  `startup_failure` or whenever a Blacksmith run (or its downstream job) remains
  queued for `>= 5m` (`CHECK_BLACKSMITH_FALLBACK_MS`, default `300000`).
- Autonomous Fleet workers must **not** revert `fleet-check-orchestrator.yml` or
  `checks_orchestrator.ts` back to GitHub-only placement; `test_check_runner_policy.py`
  enforces this contract in CI.
