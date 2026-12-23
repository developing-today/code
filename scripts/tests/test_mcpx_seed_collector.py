#!/usr/bin/env python3
"""Tests for scripts/mcpx-seed-collector.sh (#23263).

Drives the real collector against a stubbed `gh` on PATH plus a local
bare git remote, so the two #23263 oracles are exercised end to end:
  - >200 eligible runs are enumerated (the old `--limit 200` cap silently
    dropped everything older), including an older failing run;
  - a record already on the bot/seeds branch survives the update even
    though it is absent from the latest batch.

Stdlib unittest, run like the other scripts/tests: `python3 <this file>`.
"""

import json
import os
import subprocess
import tempfile
import unittest
from datetime import date, timedelta
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "scripts" / "mcpx-seed-collector.sh"

# Valid canonical UUIDv7 ids (version nibble 7, variant nibble 8/9/a/b).
SEED_NEWEST = "019d0000-0000-7000-8000-000000000001"
SEED_MIDDLE = "019c8000-0000-7000-8000-000000000002"
SEED_OLDEST = "019b0000-0000-7000-8000-000000000003"
SEED_PREEXISTING = "019a0000-0000-7000-8000-000000000099"

GH_STUB = r"""#!/usr/bin/env bash
# Minimal gh stub for the seed-collector test. Data lives in $STUB_DATA:
#   pages/<n>.json   mapped run objects (one JSON array per API page)
#   seeds/<run-id>.json  seed.json contents for runs that have artifacts
set -euo pipefail
cmd="${1:-}"; shift || true
case "$cmd" in
  api)
    url="$1"
    if [[ "$url" == *"/actions/workflows/mcpx.yml/runs"* ]]; then
      page="$(sed -n 's/.*[?&]page=\([0-9]*\).*/\1/p' <<<"$url")"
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
        id="$1"
        marker="$STUB_DATA/view-$id-failed-once"
        if [ "${FAIL_VIEW_ONCE_ID:-}" = "$id" ] && [ ! -f "$marker" ]; then
          touch "$marker"
          echo "temporary HTTP 500" >&2
          exit 1
        fi
        if [ "${FAIL_VIEW_ALWAYS_ID:-}" = "$id" ]; then
          echo "persistent HTTP 500" >&2
          exit 1
        fi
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


def _git(cwd, *args, env):
    subprocess.run(
        ["git", *args], cwd=cwd, check=True, env=env, capture_output=True, text=True
    )


def _seed_record(seed, record_date, commit="a" * 40, result="success"):
    return {
        "seed": seed,
        "commit": commit,
        "ref": "refs/heads/main",
        "event": "push",
        "run": "https://example.invalid/run",
        "attempt": 1,
        "result": result,
        "derivation": "v1",
        "generators": "",
        "date": record_date,
    }


class SeedCollectorTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        tmp_path = Path(self.tmp.name)
        self.git_env = dict(
            os.environ,
            GIT_AUTHOR_NAME="Test",
            GIT_AUTHOR_EMAIL="t@example.invalid",
            GIT_COMMITTER_NAME="Test",
            GIT_COMMITTER_EMAIL="t@example.invalid",
        )
        remote = tmp_path / "remote.git"
        self.work = tmp_path / "work"
        subprocess.run(
            ["git", "init", "--bare", str(remote)], check=True, capture_output=True
        )
        subprocess.run(
            ["git", "clone", str(remote), str(self.work)],
            check=True,
            capture_output=True,
            env=self.git_env,
        )
        store = self.work / "pkgs" / "mcpx" / "testdata" / "seeds" / "v1"
        store.mkdir(parents=True)
        (store / "README.md").write_text("seed store\n")
        _git(self.work, "add", ".", env=self.git_env)
        _git(self.work, "commit", "-m", "init", env=self.git_env)
        _git(self.work, "branch", "-M", "main", env=self.git_env)
        _git(self.work, "push", "origin", "main", env=self.git_env)

        # Pre-existing record, only on bot/seeds (absent from the batch).
        _git(self.work, "checkout", "-b", "bot/seeds", env=self.git_env)
        old = store / "2026" / "01" / f"{SEED_PREEXISTING}.json"
        old.parent.mkdir(parents=True)
        old.write_text(json.dumps(_seed_record(SEED_PREEXISTING, "2026-01-05")))
        _git(self.work, "add", ".", env=self.git_env)
        _git(self.work, "commit", "-m", "old batch", env=self.git_env)
        _git(self.work, "push", "origin", "bot/seeds", env=self.git_env)
        _git(self.work, "checkout", "main", env=self.git_env)

        # Stub gh + paginated runs: 255 eligible runs over two pages, the
        # oldest a failing run. Only three runs carry a test-seed artifact.
        self.data = tmp_path / "stub-data"
        (self.data / "pages").mkdir(parents=True)
        (self.data / "seeds").mkdir()
        runs = []
        for i in range(255):
            # Newest first: run 1 is 2026-12-10, run 255 is 2026-09-20.
            day_offset = (i * 81) // 254  # 0..81 days back from 2026-12-10
            created = date(2026, 12, 10) - timedelta(days=day_offset)
            runs.append(
                {
                    "databaseId": 1000 + i + 1,
                    "headSha": f"{i + 1:040x}",
                    "headBranch": "main",
                    "event": "push",
                    "conclusion": "failure" if i == 254 else "success",
                    "url": f"https://example.invalid/run/{1000 + i + 1}",
                    "createdAt": f"{created.isoformat()}T06:00:00Z",
                }
            )
        (self.data / "pages" / "1.json").write_text(json.dumps(runs[:150]))
        (self.data / "pages" / "2.json").write_text(json.dumps(runs[150:]))
        (self.data / "pages" / "3.json").write_text("[]")
        for run_id, seed, record_date in (
            (1001, SEED_NEWEST, "2026-12-10"),
            (1200, SEED_MIDDLE, "2026-10-15"),
            (1255, SEED_OLDEST, "2026-09-20"),
        ):
            rec = _seed_record(
                seed,
                record_date,
                result="failure" if seed == SEED_OLDEST else "success",
            )
            (self.data / "seeds" / f"{run_id}.json").write_text(json.dumps(rec))

        bindir = tmp_path / "bin"
        bindir.mkdir()
        gh = bindir / "gh"
        gh.write_text(GH_STUB)
        gh.chmod(0o755)

        self.env = dict(
            self.git_env,
            PATH=f"{bindir}:{os.environ['PATH']}",
            GITHUB_REPOSITORY="fake/repo",
            STUB_DATA=str(self.data),
        )

    def tearDown(self):
        self.tmp.cleanup()

    def test_collects_beyond_200_runs_and_preserves_existing_records(self):
        proc = subprocess.run(
            ["bash", str(SCRIPT)],
            cwd=self.work,
            env=self.env,
            capture_output=True,
            text=True,
            timeout=300,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)

        store = self.work / "pkgs" / "mcpx" / "testdata" / "seeds" / "v1"
        # Oracle 1: the older failing run (255th of 255, past the old
        # 200 cap) is collected, as are the middle and newest runs.
        oldest = store / "2026" / "09" / f"{SEED_OLDEST}.json"
        self.assertTrue(oldest.exists())
        self.assertEqual(json.loads(oldest.read_text())["result"], "failure")
        self.assertTrue((store / "2026" / "10" / f"{SEED_MIDDLE}.json").exists())
        self.assertTrue((store / "2026" / "12" / f"{SEED_NEWEST}.json").exists())
        # Oracle 2: the record already on bot/seeds survives the update.
        self.assertTrue((store / "2026" / "01" / f"{SEED_PREEXISTING}.json").exists())
        # The batch was committed on bot/seeds and a PR created.
        self.assertTrue((self.data / "pr-created").exists())
        log = subprocess.run(
            ["git", "log", "--oneline", "bot/seeds"],
            cwd=self.work,
            capture_output=True,
            text=True,
            check=True,
        ).stdout
        self.assertIn("collect run seeds", log)

    def test_retries_transient_metadata_error_and_skips_persistent_error(self):
        self.env["FAIL_VIEW_ONCE_ID"] = "1001"
        self.env["FAIL_VIEW_ALWAYS_ID"] = "1200"
        proc = subprocess.run(
            ["bash", str(SCRIPT)],
            cwd=self.work,
            env=self.env,
            capture_output=True,
            text=True,
            timeout=300,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        store = self.work / "pkgs" / "mcpx" / "testdata" / "seeds" / "v1"
        self.assertTrue((store / "2026" / "12" / f"{SEED_NEWEST}.json").exists())
        self.assertFalse((store / "2026" / "10" / f"{SEED_MIDDLE}.json").exists())
        self.assertTrue((store / "2026" / "09" / f"{SEED_OLDEST}.json").exists())
        self.assertIn(
            "run 1200: could not fetch attempt metadata after 3 tries; skipping",
            proc.stdout,
        )

    def test_poisoned_git_env_does_not_redirect(self):
        """#24143: inherited GIT_* must not steer checkout/merge/
        commit/push to a decoy repo; batch lands on bot/seeds here."""
        decoy = Path(self.tmp.name) / "decoy"
        subprocess.run(
            ["git", "init", "-q", "-b", "main", str(decoy)],
            check=True,
            capture_output=True,
        )
        env = dict(
            self.env,
            GIT_DIR=str(decoy / ".git"),
            GIT_WORK_TREE=str(decoy),
            GIT_INDEX_FILE=str(decoy / ".git/index"),
            GIT_OBJECT_DIRECTORY=str(decoy / ".git/objects"),
            GIT_ALTERNATE_OBJECT_DIRECTORIES=str(decoy / ".git/objects"),
            GIT_COMMON_DIR=str(decoy / ".git"),
        )
        proc = subprocess.run(
            ["bash", str(SCRIPT)],
            cwd=self.work,
            env=env,
            capture_output=True,
            text=True,
            timeout=300,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        store = self.work / "pkgs" / "mcpx" / "testdata" / "seeds" / "v1"
        self.assertTrue((store / "2026" / "12" / f"{SEED_NEWEST}.json").exists())
        self.assertTrue((self.data / "pr-created").exists())

    def _run_refused(self, args=(), **env_overrides):
        env = dict(self.env, **env_overrides)
        proc = subprocess.run(
            ["bash", str(SCRIPT), *args],
            cwd=self.work,
            env=env,
            capture_output=True,
            text=True,
            timeout=60,
        )
        self.assertEqual(proc.returncode, 2, proc.stdout + proc.stderr)
        # Refusal happens before any checkout/merge: still on main.
        branch = subprocess.run(
            ["git", "branch", "--show-current"],
            cwd=self.work,
            capture_output=True,
            text=True,
            check=True,
        ).stdout.strip()
        self.assertEqual(branch, "main")

    def test_refuses_arguments_and_misshapen_env(self):
        # #23853: a mutating collector must account for its whole
        # command line and env before touching git or gh; a zero or
        # garbled page cap previously enumerated nothing and exited 0.
        self._run_refused(args=("--bogus",))
        self._run_refused(SEED_COLLECTOR_MAX_PAGES="0")
        self._run_refused(SEED_COLLECTOR_MAX_PAGES="abc")
        self._run_refused(SEED_COLLECTOR_MAX_PAGES="")
        self._run_refused(SEED_COLLECTOR_RETENTION_DAYS="0")
        self._run_refused(SEED_COLLECTOR_RETENTION_DAYS="-5")
        self._run_refused(SEED_COLLECTOR_STORE="")
        self._run_refused(SEED_COLLECTOR_BRANCH="")
        # #23952: branch/store/repository are git/gh operands, not
        # free text: a colon branch is a push refspec, main is the
        # default branch, a traversing/absolute store stages outside
        # the seed store, and a misshapen repository steers gh api.
        self._run_refused(SEED_COLLECTOR_BRANCH="bot:refs/heads/main")
        self._run_refused(SEED_COLLECTOR_BRANCH="main")
        self._run_refused(SEED_COLLECTOR_BRANCH="--force")
        self._run_refused(SEED_COLLECTOR_BRANCH="bot seeds")
        self._run_refused(SEED_COLLECTOR_STORE="../outside")
        self._run_refused(SEED_COLLECTOR_STORE="/tmp/outside")
        self._run_refused(SEED_COLLECTOR_STORE="pkgs/../outside")
        self._run_refused(GITHUB_REPOSITORY="fake/repo/extra")
        self._run_refused(GITHUB_REPOSITORY="../repo")
        self._run_refused(SEED_COLLECTOR_MAX_PAGES="99999999999999999999")
        self._run_refused(SEED_COLLECTOR_RETENTION_DAYS="99999")

    def test_misshapen_seed_date_is_skipped_not_stored(self):
        # #23853: like a non-UUIDv7 seed id, a misshapen date must be
        # a logged skip, never a record under garbage path components.
        bad = self.data / "seeds" / "1001.json"
        rec = json.loads(bad.read_text())
        rec["date"] = "not-a-date"
        bad.write_text(json.dumps(rec))
        proc = subprocess.run(
            ["bash", str(SCRIPT)],
            cwd=self.work,
            env=self.env,
            capture_output=True,
            text=True,
            timeout=300,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("is not YYYY-MM-DD; skipping", proc.stdout)
        store = self.work / "pkgs" / "mcpx" / "testdata" / "seeds" / "v1"
        stored = [p.name for p in store.rglob("*.json")]
        self.assertNotIn(f"{SEED_NEWEST}.json", stored)
        self.assertIn(f"{SEED_MIDDLE}.json", stored)

    def test_impossible_seed_date_is_skipped_not_stored(self):
        # #23952: 2026-02-30 matches the YYYY-MM-DD shape but is not
        # a real calendar date; storing it breaks the seedstore guard
        # for the whole batch.
        bad = self.data / "seeds" / "1001.json"
        rec = json.loads(bad.read_text())
        rec["date"] = "2026-02-30"
        bad.write_text(json.dumps(rec))
        proc = subprocess.run(
            ["bash", str(SCRIPT)],
            cwd=self.work,
            env=self.env,
            capture_output=True,
            text=True,
            timeout=300,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("is not a real calendar date; skipping", proc.stdout)
        store = self.work / "pkgs" / "mcpx" / "testdata" / "seeds" / "v1"
        stored = [p.name for p in store.rglob("*.json")]
        self.assertNotIn(f"{SEED_NEWEST}.json", stored)
        self.assertIn(f"{SEED_MIDDLE}.json", stored)

    def test_newline_env_value_cannot_forge_log_lines(self):
        # #24205: env-derived values in refusal diagnostics are
        # %q-quoted; a newline-bearing value must not forge
        # ::error:: workflow-command or PASS verdict lines.
        payload = "bad\n::error::forged\nPASS: forged"
        for overrides in (
            {"SEED_COLLECTOR_BRANCH": payload},
            {"SEED_COLLECTOR_STORE": payload},
            {"GITHUB_REPOSITORY": payload},
            {"SEED_COLLECTOR_MAX_PAGES": payload},
        ):
            env = dict(self.env, **overrides)
            proc = subprocess.run(
                ["bash", str(SCRIPT)],
                cwd=self.work,
                env=env,
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertEqual(proc.returncode, 2, proc.stdout + proc.stderr)
            for line in (proc.stdout + proc.stderr).splitlines():
                self.assertFalse(line.startswith("::error::"), line)
                self.assertFalse(line.startswith("PASS:"), line)


if __name__ == "__main__":
    unittest.main()
