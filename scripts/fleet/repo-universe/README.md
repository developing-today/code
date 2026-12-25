# Repo-Universe Pipeline (`scripts/fleet/repo-universe`)

Inventory, read-only issue delta detection, and issue pull-in automation for the
`developing-today` repository universe (tracked under `#1511`).

## Components

| Script            | Role                                                                                                                                                                                                                                                                                                                                                                                          | Issue   | Regression Suite       |
| :---------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------ | :--------------------- |
| `generate.py`     | Generates [`doc/fleet/repo-universe.yaml`](../../../doc/fleet/repo-universe.yaml) from GitHub repository enumeration (`orgs/developing-today/repos`, `orgs/developing-today-forks/repos`, and `user/repos?affiliation=owner` for `dezren39`) plus the 2026-10-27 census.                                                                                                                      | `#1650` | `test_generate.py`     |
| `check_issues.py` | Scheduled, read-only checker that reads `doc/fleet/repo-universe.yaml`, fetches paginated GitHub issues (excluding PRs) for repos with effective watch `issues`, diffs against persisted state, baselines on first run, emits a dated delta report, and exits non-zero without mutating state on fetch failure.                                                                               | `#1651` | `test_check_issues.py` |
| `pull_in.py`      | Write-side mirror that opens `[<owner>/<repo>#<n>] <source title>` issues in `developing-today/code` with marker `<!-- repo-universe:source=<owner>/<repo>#<n> -->` and labels `source/universe` + `universe/<class>`, retitles open mirrors on title change, comments source links on `closed`/`reopened`, respects local conversion when the marker is removed, and baselines on first run. | `#1652` | `test_pull_in.py`      |

## Scheduled Timers & CI

All scheduled entries for this directory are cataloged in
[`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md)
(Surface 2b user systemd timers and Surface 4 GitHub Actions workflows):

| Unit / Workflow                                                          | Schedule                                                        | Ordering / Trigger                                                                                                                                                                     | Definition                                                                                                                                                                     |
| :----------------------------------------------------------------------- | :-------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `repo-universe-issue-check.timer` -> `repo-universe-issue-check.service` | `OnCalendar=daily`, `Persistent=true`, `RandomizedDelaySec=30m` | `Type=oneshot`, `After=network-online.target`, `Wants=network-online.target`; runs `check_issues.py --inventory %h/git/code/doc/fleet/repo-universe.yaml`                              | [`systemd/repo-universe-issue-check.timer`](systemd/repo-universe-issue-check.timer), [`systemd/repo-universe-issue-check.service`](systemd/repo-universe-issue-check.service) |
| `repo-universe-pull-in.timer` -> `repo-universe-pull-in.service`         | `OnCalendar=daily`, `Persistent=true`, `RandomizedDelaySec=30m` | `Type=oneshot`, `After=network-online.target repo-universe-issue-check.service`, `Wants=network-online.target`; runs `pull_in.py --inventory %h/git/code/doc/fleet/repo-universe.yaml` | [`systemd/repo-universe-pull-in.timer`](systemd/repo-universe-pull-in.timer), [`systemd/repo-universe-pull-in.service`](systemd/repo-universe-pull-in.service)                 |
| `repo-universe-tests.yml`                                                | `cron: "37 5 * * *"` (daily 05:37 UTC) + `workflow_dispatch`    | GitHub Actions (`ubuntu-latest`, Python `3.12`); asserts all three `test_*.py` files exist and runs stdlib `unittest` discovery                                                        | [`../../../.github/workflows/repo-universe-tests.yml`](../../../.github/workflows/repo-universe-tests.yml)                                                                     |

## Running Tests Locally

All three regression suites use the Python standard library `unittest` module
with offline fixtures:

```bash
python3 -m unittest discover -s scripts/fleet/repo-universe -p 'test_*.py' -v
```
| Script | Role | Issue | Regression Suite |
| :--- | :--- | :--- | :--- |
| `generate.py` | Generates [`doc/fleet/repo-universe.yaml`](../../../doc/fleet/repo-universe.yaml) from GitHub repository enumeration (`orgs/developing-today/repos`, `orgs/developing-today-forks/repos`, and `user/repos?affiliation=owner` for `dezren39`) plus the 2026-10-27 census. | `#1650` | `test_generate.py` |
| `check_issues.py` | Scheduled, read-only checker that reads `doc/fleet/repo-universe.yaml`, fetches paginated GitHub issues (excluding PRs) for repos with effective watch `issues`, diffs against persisted state, baselines on first run, emits a dated delta report, and exits non-zero without mutating state on fetch failure. | `#1651` | `test_check_issues.py` |
| `pull_in.py` | Write-side mirror that opens `[<owner>/<repo>#<n>] <source title>` issues in `developing-today/code` with marker `<!-- repo-universe:source=<owner>/<repo>#<n> -->` and labels `source/universe` + `universe/<class>`, retitles open mirrors on title change, comments source links on `closed`/`reopened`, respects local conversion when the marker is removed, and baselines on first run. | `#1652` | `test_pull_in.py` |
| Unit / Workflow | Schedule | Ordering / Trigger | Definition |
| :--- | :--- | :--- | :--- |
| `repo-universe-issue-check.timer` -> `repo-universe-issue-check.service` | `OnCalendar=daily`, `Persistent=true`, `RandomizedDelaySec=30m` | `Type=oneshot`, `After=network-online.target`, `Wants=network-online.target`; runs `check_issues.py --inventory %h/git/code/doc/fleet/repo-universe.yaml` | [`systemd/repo-universe-issue-check.timer`](systemd/repo-universe-issue-check.timer), [`systemd/repo-universe-issue-check.service`](systemd/repo-universe-issue-check.service) |
| `repo-universe-pull-in.timer` -> `repo-universe-pull-in.service` | `OnCalendar=daily`, `Persistent=true`, `RandomizedDelaySec=30m` | `Type=oneshot`, `After=network-online.target repo-universe-issue-check.service`, `Wants=network-online.target`; runs `pull_in.py --inventory %h/git/code/doc/fleet/repo-universe.yaml` | [`systemd/repo-universe-pull-in.timer`](systemd/repo-universe-pull-in.timer), [`systemd/repo-universe-pull-in.service`](systemd/repo-universe-pull-in.service) |
| `repo-universe-tests.yml` | `cron: "37 5 * * *"` (daily 05:37 UTC) + `workflow_dispatch` | GitHub Actions (`ubuntu-latest`, Python `3.12`); asserts all three `test_*.py` files exist and runs stdlib `unittest` discovery | [`../../../.github/workflows/repo-universe-tests.yml`](../../../.github/workflows/repo-universe-tests.yml) |
