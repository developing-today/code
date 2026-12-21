# #10417 — format auto-fix replication to muse-esp32-screen: target repo archived

Dated record, lane 0422-P (Archer, agent-work-loop delta PRESS, AUTHOR lane),
2026-12-05. Issue: developing-today/code#10417 (replicate the format auto-fix
workflow proven in developing-today/code#2015 to the muse-esp32-screen repo).

## Verdict

The replication cannot land: the target repository is **archived and
read-only**. The adapted workflow is authored and preserved in
`supplements/auto-format.yml` in this folder; it can be pushed unchanged the
moment the repo is unarchived (or Drew directs a different target). The issue
carries the same verdict and a machine-checkable wake
(issue comment 7436786874).

## Evidence (firsthand, this run, via `fleet gh api`)

- `GET repos/dezren39/muse-esp32-screen` resolves to
  `developing-today-vendored/muse-esp32-screen` — the repo moved orgs.
  Default branch `main`, issues disabled, last push 2026-10-24.
- Tree census (272 files): js 39, py 14, cpp/h 9, md 22, yaml 8, json 3 —
  meaningful formattable sources exist, so the issue's "no formattable
  sources" close-out does not apply. No formatter config and no `.github/`
  directory exist yet. `web/package.json` shows plain ES modules with
  node/python tooling scripts.
- A contents PUT of the workflow to `.github/workflows/auto-format.yml` on
  `main` was attempted and refused by GitHub:
  `403 Repository was archived so is read-only.`

## The adapted workflow (supplements/auto-format.yml)

Adapted from the PoC in this repo (`.github/workflows/auto-format.yml`),
keeping its four invariants:

1. Formatting never gates a merge — the workflow is not a required check;
   it repairs `main` after the fact.
2. A pass is never cancelled mid-commit — `cancel-in-progress: false`.
3. A success marker prevents re-processing and loops — the bot's own
   `style(treefmt): auto-format on main` commit is the marker; each pass
   formats only files changed since that commit (fallback: last 25 hours),
   so a bot commit is never re-processed.
4. Bot commits go directly to the default branch with the message
   `style(treefmt): auto-format on main`.

Adaptations for the target repo: no nix/treefmt and no automation PAT
exist there, so the pass uses the default `GITHUB_TOKEN`
(`contents: write`) and the repo's own formatters — prettier for
js/mjs/json/md/yaml, black for py, clang-format for c/cpp/h — on an hourly
schedule plus `workflow_dispatch` (the PoC's 15-minute cadence is sized
for this repo's merge rate, not a low-traffic mirror).

## Wake

Machine-checkable: `GET repos/developing-today-vendored/muse-esp32-screen`
returns `archived == false`. On wake: push `supplements/auto-format.yml`
to `.github/workflows/auto-format.yml` on `main`, commit a deliberately
misformatted file to `main`, dispatch the workflow, and record the
correcting bot commit + run link on #10417 (its acceptance criterion),
then remove the probe file.
