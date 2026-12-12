"""Tests for scripts/mcpx-seed-collector.sh (#23263).

Drives the real collector against a stubbed `gh` on PATH plus a local
bare git remote, so the two #23263 oracles are exercised end to end:
  - >200 eligible runs are enumerated (the old `--limit 200` cap silently
    dropped everything older), including an older failing run;
  - a record already on the bot/seeds branch survives the update even
    though it is absent from the latest batch.
"""

import json
import os
import subprocess
from datetime import date, timedelta
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "scripts" / "mcpx-seed-collector.sh"

# Valid canonical UUIDv7 ids (version nibble 7, variant nibble 8/9/a/b).
SEED_NEWEST = "019d0000-0000-7000-8000-000000000001"
SEED_MIDDLE = "019c8000-0000-7000-8000-000000000002"
SEED_OLDEST = "019b0000-0000-7000-8000-000000000003"
SEED_PREEXISTING = "019a0000-0000-7000-8000-000000000099"

GH_STUB = """#!/usr/bin/env bash
# Minimal gh stub for the seed-collector test. Data lives in $STUB_DATA:
#   pages/<n>.json   mapped run objects (one JSON array per API page)
#   seeds/<run-id>.json  seed.json contents for runs that have artifacts
set -euo pipefail
cmd="${1:-}"; shift || true
case "$cmd" in
  api)
    url="$1"
    if [[ "$url" == *"/actions/workflows/mcpx.yml/runs"* ]]; then
      page="$(grep -o 'page=[0-9]*' <<<"$url" | cut -d= -f2)"
      f="$STUB_DATA/pages/$page.json"
      [ -f "$f" ] && jq -c '.[]' "$f" || true
    elif [[ "$url" == *"/pulls" ]]; then
      echo 0
    else
      echo "stub: unexpected api url $url" >&2; exit 1
    fi
    ;;
  run)
    sub="$1"; shift
    case "$sub" in
      download)
        id="$1"; shift
        dir=""
        while [ $# -gt 0 ]; do
          case "$1" in
            --dir) dir="$2"; shift 2 ;;
            *) shift ;;
          esac
        done
        src="$STUB_DATA/seeds/$id.json"
        [ -f "$src" ] || exit 1
        mkdir -p "$dir"
        cp "$src" "$dir/seed.json"
        ;;
      view)
        echo 1
        ;;
      *) echo "stub: unexpected run subcommand $sub" >&2; exit 1 ;;
    esac
    ;;
  pr)
    sub="$1"; shift
    case "$sub" in
      list) : ;;  # no open PR: prints nothing
      create)
        echo "https://example.invalid/fake/repo/pull/1"
        touch "$STUB_DATA/pr-created"
        ;;
      *) echo "stub: unexpected pr subcommand $sub" >&2; exit 1 ;;
    esac
    ;;
  *) echo "stub: unexpected gh command $cmd" >&2; exit 1 ;;
esac
"""


def _git(cwd, *args, env=None):
    subprocess.run(["git", *args], cwd=cwd, check=True, env=env,
                   capture_output=True, text=True)


def _seed_record(seed, date, commit="a" * 40, result="success"):
    return {
        "seed": seed, "commit": commit, "ref": "refs/heads/main",
        "event": "push", "run": "https://example.invalid/run",
        "attempt": 1, "result": result, "derivation": "v1",
        "generators": "", "date": date,
    }


@pytest.fixture()
def collector_env(tmp_path):
    """A work clone + bare remote + stubbed gh; returns (work, data, env)."""
    git_env = dict(os.environ,
                   GIT_AUTHOR_NAME="Test", GIT_AUTHOR_EMAIL="t@example.invalid",
                   GIT_COMMITTER_NAME="Test",
                   GIT_COMMITTER_EMAIL="t@example.invalid")
    remote = tmp_path / "remote.git"
    work = tmp_path / "work"
    subprocess.run(["git", "init", "--bare", str(remote)], check=True,
                   capture_output=True)
    subprocess.run(["git", "clone", str(remote), str(work)], check=True,
                   capture_output=True, env=git_env)
    store = work / "pkgs" / "mcpx" / "testdata" / "seeds" / "v1"
    store.mkdir(parents=True)
    (store / "README.md").write_text("seed store\n")
    _git(work, "add", ".", env=git_env)
    _git(work, "commit", "-m", "init", env=git_env)
    _git(work, "branch", "-M", "main", env=git_env)
    _git(work, "push", "origin", "main", env=git_env)

    # Pre-existing record, only on bot/seeds (absent from the new batch).
    _git(work, "checkout", "-b", "bot/seeds", env=git_env)
    old = store / "2026" / "01" / f"{SEED_PREEXISTING}.json"
    old.parent.mkdir(parents=True)
    old.write_text(json.dumps(_seed_record(SEED_PREEXISTING, "2026-01-05")))
    _git(work, "add", ".", env=git_env)
    _git(work, "commit", "-m", "old batch", env=git_env)
    _git(work, "push", "origin", "bot/seeds", env=git_env)
    _git(work, "checkout", "main", env=git_env)

    # Stub gh + paginated runs: 255 eligible runs over two pages, the
    # oldest a failing run. Only three runs carry a test-seed artifact.
    data = tmp_path / "stub-data"
    (data / "pages").mkdir(parents=True)
    (data / "seeds").mkdir()
    runs = []
    for i in range(255):
        # Newest first: run 1 is 2026-12-10, run 255 is 2026-09-20.
        day_offset = (i * 81) // 254  # 0..81 days back from 2026-12-10
        created = date(2026, 12, 10) - timedelta(days=day_offset)
        runs.append({
            "databaseId": 1000 + i + 1,
            "headSha": f"{i + 1:040x}",
            "headBranch": "main",
            "event": "push",
            "conclusion": "failure" if i == 254 else "success",
            "url": f"https://example.invalid/run/{1000 + i + 1}",
            "createdAt": f"{created.isoformat()}T06:00:00Z",
        })
    (data / "pages" / "1.json").write_text(json.dumps(runs[:150]))
    (data / "pages" / "2.json").write_text(json.dumps(runs[150:]))
    (data / "pages" / "3.json").write_text("[]")
    for run_id, seed, date in (
        (1001, SEED_NEWEST, "2026-12-10"),
        (1200, SEED_MIDDLE, "2026-10-15"),
        (1255, SEED_OLDEST, "2026-09-20"),
    ):
        rec = _seed_record(seed, date, result="failure" if seed == SEED_OLDEST else "success")
        (data / "seeds" / f"{run_id}.json").write_text(json.dumps(rec))

    bindir = tmp_path / "bin"
    bindir.mkdir()
    gh = bindir / "gh"
    gh.write_text(GH_STUB)
    gh.chmod(0o755)

    env = dict(git_env,
               PATH=f"{bindir}:{os.environ['PATH']}",
               GITHUB_REPOSITORY="fake/repo",
               STUB_DATA=str(data))
    return work, data, env


def test_collects_beyond_200_runs_and_preserves_existing_records(collector_env):
    work, data, env = collector_env
    proc = subprocess.run(["bash", str(SCRIPT)], cwd=work, env=env,
                          capture_output=True, text=True, timeout=300)
    assert proc.returncode == 0, proc.stdout + proc.stderr

    store = work / "pkgs" / "mcpx" / "testdata" / "seeds" / "v1"
    # Oracle 1: the older failing run (255th of 255, past the old 200 cap)
    # is collected, as are the middle and newest runs.
    oldest = store / "2026" / "09" / f"{SEED_OLDEST}.json"
    assert oldest.exists()
    assert json.loads(oldest.read_text())["result"] == "failure"
    assert (store / "2026" / "10" / f"{SEED_MIDDLE}.json").exists()
    assert (store / "2026" / "12" / f"{SEED_NEWEST}.json").exists()
    # Oracle 2: the record already on bot/seeds survives the update.
    assert (store / "2026" / "01" / f"{SEED_PREEXISTING}.json").exists()
    # The batch was committed on bot/seeds and a PR created.
    assert (data / "pr-created").exists()
    log = subprocess.run(["git", "log", "--oneline", "bot/seeds"],
                         cwd=work, capture_output=True, text=True,
                         check=True).stdout
    assert "collect run seeds" in log
