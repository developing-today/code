#!/usr/bin/env python3
"""Tests for scripts/turso-mesh-restic-runner.py — #14247 (#13455 slice 2).

Oracles:
- Fake-restic oracle: a fixture ``restic`` executable records every
  invocation (argv + the staged files it was handed) into a JSON-lines
  log inside a fixture repository directory. The runner's behaviour is
  asserted against that log: exactly one ``backup`` per database, with
  tags ``class-a``, ``mesh=turso-mesh`` and ``db=<name>``; the staged
  snapshot directory restic received contains the compressed dump and
  a ``manifest.json`` whose per-table row counts equal a recount of
  the fixture SQLite file the export seam produced (the slice-1
  manifest oracle); exactly one ``forget`` carrying the design §5
  retention numbers (keep-daily 7 / keep-weekly 8 / keep-monthly 12)
  with ``--prune``.
- Failure-isolation oracle: an export seam that fails for one named
  database still yields snapshots for the other two, the failing
  database's own report entry, and a non-zero runner exit.
- Class-B planner oracle: a fake exporter call log and fake Restic argv
  log are compared with the supplied due-cohort plan; only its names
  are exported, all snapshots/retention carry the class-B tag, an
  injected sibling failure is recorded without stopping a successful
  database, and class-A/off-cohort names in the plan are rejected before
  commands.
- Runtime-inventory oracle: the cohort planner is the date/name reference;
  fake stdin/file inventories must produce only the planner's due class-B
  names in the run record and fake exporter/Restic logs.

Run:  python3 -m pytest pkgs/cold-store-reaper/tests/test_turso_mesh_restic_runner.py
"""

import contextlib
import io
import importlib.util
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

PKG = Path(__file__).resolve().parent.parent
SCRIPT = PKG / "scripts" / "turso-mesh-restic-runner.py"

spec = importlib.util.spec_from_file_location("turso_mesh_restic_runner", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class RunnerFixture(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.repo = root / "repo"
        self.repo.mkdir()
        self.log = root / "restic-log.jsonl"
        self.export_log = root / "export-log.txt"
        bin_dir = root / "bin"
        bin_dir.mkdir()
        self.restic = bin_dir / "restic"
        self.restic.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "from pathlib import Path\n"
            "log = os.environ['FAKE_RESTIC_LOG']\n"
            "args = sys.argv[1:]\n"
            "entry = {'argv': args}\n"
            "entry['restic_password'] = os.environ.get('RESTIC_PASSWORD')\n"
            "if 'backup' in args:\n"
            "    stage = Path(args[args.index('backup') + 1])\n"
            "    entry['staged'] = sorted(p.name for p in stage.iterdir())\n"
            "    manifest = stage / 'manifest.json'\n"
            "    if manifest.is_file():\n"
            "        entry['manifest'] = json.loads(manifest.read_text())\n"
            "    for p in stage.iterdir():\n"
            "        if p.name.endswith('.sql.zst'):\n"
            "            entry['dump_zst'] = p.read_text()\n"
            "with open(log, 'a') as fh:\n"
            "    fh.write(json.dumps(entry) + '\\n')\n"
            "if 'backup' in args and os.environ.get('FAKE_RESTIC_FAIL') in args:\n"
            "    sys.exit(4)\n"
        )
        self.restic.chmod(0o755)
        self.exporter = bin_dir / "export-one.py"
        self.exporter.write_text(
            "#!/usr/bin/env python3\n"
            "import os, sqlite3, sys\n"
            "from pathlib import Path\n"
            "db, dump, sqlite = sys.argv[1], sys.argv[2], sys.argv[3]\n"
            "with open(os.environ['FAKE_EXPORT_LOG'], 'a') as fh:\n"
            "    fh.write(db + '\\n')\n"
            "if db == os.environ.get('FAKE_EXPORT_FAIL', ''):\n"
            "    sys.exit(3)\n"
            "if os.environ.get('FAKE_EXPORT_BIG'):\n"
            "    line = \"INSERT INTO t VALUES (1, 'a');\\n\"\n"
            "    with open(dump, 'w') as fh:\n"
            "        fh.write('CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT);\\n')\n"
            "        for _ in range(90000):\n"
            "            fh.write(line)\n"
            "conn = sqlite3.connect(sqlite)\n"
            "conn.execute('CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)')\n"
            "conn.executemany('INSERT INTO t VALUES (?, ?)', [(1, 'a'), (2, 'b')])\n"
            "conn.commit(); conn.close()\n"
            "if not os.environ.get('FAKE_EXPORT_BIG'):\n"
            "    Path(dump).write_text(\"CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT);\\nINSERT INTO t VALUES (1, 'a');\\nINSERT INTO t VALUES (2, 'b');\\nCOMMIT;\\n\")\n"
        )
        self.exporter.chmod(0o755)
        self.work = root / "work"
        self.env = dict(os.environ)
        self.env["FAKE_RESTIC_LOG"] = str(self.log)
        self.env["FAKE_EXPORT_LOG"] = str(self.export_log)
        self.env["RESTIC_PASSWORD"] = "fixture-only"

    def tearDown(self):
        self.tmp.cleanup()

    def run_runner(self, extra_env=None, password_env="RESTIC_PASSWORD", drop_env=()):
        env = dict(self.env)
        if extra_env:
            env.update(extra_env)
        for name in drop_env:
            env.pop(name, None)
        old = dict(os.environ)
        os.environ.clear()
        os.environ.update(env)
        try:
            return mod.run(
                list(mod.CLASS_A_DATABASES),
                str(self.repo),
                "%s {db} {dump} {sqlite}" % self.exporter,
                str(self.work),
                restic_bin=str(self.restic),
                compress_cmd="cat",
                password_env=password_env,
                exported_at="2026-11-24T00:00:00Z",
            )
        finally:
            os.environ.clear()
            os.environ.update(old)

    def entries(self):
        if not self.log.exists():
            return []
        return [json.loads(l) for l in self.log.read_text().splitlines() if l.strip()]

    def run_cli(self, args, extra_env=None, stdin_text=None):
        env = dict(self.env)
        if extra_env:
            env.update(extra_env)
        old = dict(os.environ)
        old_stdin = sys.stdin
        os.environ.clear()
        os.environ.update(env)
        if stdin_text is not None:
            sys.stdin = io.StringIO(stdin_text)
        out = io.StringIO()
        err = io.StringIO()
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                try:
                    status = mod.main(args)
                except SystemExit as exc:
                    status = exc.code
            return status, out.getvalue(), err.getvalue()
        finally:
            sys.stdin = old_stdin
            os.environ.clear()
            os.environ.update(old)

    def run_plan(self, plan, extra_env=None):
        plan_path = self.repo.parent / "due-plan.json"
        plan_path.write_text(json.dumps(plan), encoding="utf-8")
        args = [
            "run",
            "--repo",
            str(self.repo),
            "--export-cmd",
            "%s {db} {dump} {sqlite}" % self.exporter,
            "--plan",
            str(plan_path),
            "--work",
            str(self.work),
            "--restic-bin",
            str(self.restic),
            "--compress-cmd",
            "cat",
            "--exported-at",
            "2026-12-04T00:00:00Z",
        ]
        return self.run_cli(args, extra_env=extra_env)

    def run_inventory(
        self, inventory, date_text=None, file_input=False, extra_env=None
    ):
        if file_input:
            inventory_path = self.repo.parent / "inventory.txt"
            inventory_path.write_text(inventory, encoding="utf-8")
            inventory_arg = str(inventory_path)
            stdin_text = None
        else:
            inventory_arg = "-"
            stdin_text = inventory
        args = [
            "run",
            "--repo",
            str(self.repo),
            "--export-cmd",
            "%s {db} {dump} {sqlite}" % self.exporter,
            "--inventory",
            inventory_arg,
            "--work",
            str(self.work),
            "--restic-bin",
            str(self.restic),
            "--compress-cmd",
            "cat",
            "--exported-at",
            "2026-12-04T00:00:00Z",
        ]
        if date_text is not None:
            args += ["--date", date_text]
        return self.run_cli(args, extra_env=extra_env, stdin_text=stdin_text)

    def export_calls(self):
        if not self.export_log.exists():
            return []
        return self.export_log.read_text().splitlines()


class RunnerAcceptance(RunnerFixture):
    def test_one_tagged_snapshot_per_db_with_manifest_and_retention(self):
        report = self.run_runner()
        self.assertEqual(report, {db: "ok" for db in mod.CLASS_A_DATABASES})
        entries = self.entries()
        backups = [e for e in entries if "backup" in e["argv"]]
        self.assertEqual(len(backups), 3)
        seen_dbs = set()
        for e in backups:
            argv = e["argv"]
            self.assertIn("class-a", argv)
            self.assertIn("mesh=turso-mesh", argv)
            db_tags = [a for a in argv if a.startswith("db=")]
            self.assertEqual(len(db_tags), 1)
            seen_dbs.add(db_tags[0][3:])
            self.assertIn("manifest.json", e["staged"])
            self.assertTrue(any(n.endswith(".sql.zst") for n in e["staged"]))
            self.assertIn("COMMIT;", e["dump_zst"])
            tables = {t["name"]: t["rows"] for t in e["manifest"]["tables"]}
            self.assertEqual(tables, {"t": 2})
        self.assertEqual(seen_dbs, set(mod.CLASS_A_DATABASES))
        forgets = [e for e in entries if "forget" in e["argv"]]
        self.assertEqual(len(forgets), 1)
        argv = forgets[0]["argv"]
        for flag, value in (
            ("--keep-daily", "7"),
            ("--keep-weekly", "8"),
            ("--keep-monthly", "12"),
        ):
            self.assertEqual(argv[argv.index(flag) + 1], value)
        self.assertIn("--prune", argv)

    def test_successful_run_removes_staging_files_for_the_next_cycle(self):
        report = self.run_runner()
        self.assertEqual(report, {db: "ok" for db in mod.CLASS_A_DATABASES})
        self.assertTrue(self.work.is_dir())
        self.assertEqual(list(self.work.iterdir()), [])

    def test_two_cycles_reuse_each_database_path_for_restic_retention(self):
        first = self.run_runner()
        self.assertEqual(first, {db: "ok" for db in mod.CLASS_A_DATABASES})
        second = self.run_runner()
        self.assertEqual(second, {db: "ok" for db in mod.CLASS_A_DATABASES})

        backups = [entry for entry in self.entries() if "backup" in entry["argv"]]
        self.assertEqual(len(backups), 6)
        paths_by_db = {}
        for entry in backups:
            argv = entry["argv"]
            db_tag = next(arg[3:] for arg in argv if arg.startswith("db="))
            stage = argv[argv.index("backup") + 1]
            paths_by_db.setdefault(db_tag, []).append(stage)
        self.assertEqual(set(paths_by_db), set(mod.CLASS_A_DATABASES))
        for paths in paths_by_db.values():
            self.assertEqual(len(paths), 2)
            self.assertEqual(paths[0], paths[1])
        self.assertEqual(list(self.work.iterdir()), [])

    def test_failed_export_also_removes_its_staging_files(self):
        report = self.run_runner(extra_env={"FAKE_EXPORT_FAIL": "atlas"})
        self.assertTrue(report["atlas"].startswith("failed:"))
        self.assertEqual(list(self.work.iterdir()), [])

    def test_custom_password_env_reaches_restic_as_restic_password(self):
        # Review finding 1: a custom --password-env NAME must reach the
        # restic child as RESTIC_PASSWORD, the interface restic reads.
        report = self.run_runner(
            extra_env={"CUSTOM_MESH_PW": "fixture-custom-secret"},
            password_env="CUSTOM_MESH_PW",
            drop_env=("RESTIC_PASSWORD",),
        )
        self.assertEqual(report, {db: "ok" for db in mod.CLASS_A_DATABASES})
        entries = self.entries()
        self.assertTrue(entries)
        for e in entries:
            self.assertEqual(e["restic_password"], "fixture-custom-secret")

    def test_large_dump_manifest_hashes_streaming_content(self):
        # Review finding 2: a multi-MiB dump (spanning the 1 MiB hash
        # chunks) manifests with the sha256 of its full content without
        # the runner loading it whole.
        import hashlib

        report = self.run_runner(extra_env={"FAKE_EXPORT_BIG": "1"})
        self.assertEqual(report, {db: "ok" for db in mod.CLASS_A_DATABASES})
        backups = [e for e in self.entries() if "backup" in e["argv"]]
        self.assertEqual(len(backups), 3)
        for e in backups:
            content = e["dump_zst"].encode()
            self.assertGreater(len(content), 2 * 1024 * 1024)
            self.assertEqual(
                e["manifest"]["dump_sha256"],
                hashlib.sha256(content).hexdigest(),
            )

    def test_one_db_failure_does_not_block_others(self):
        report = self.run_runner(extra_env={"FAKE_EXPORT_FAIL": "atlas"})
        self.assertEqual(report["fleet-queue"], "ok")
        self.assertEqual(report["fleet-platform"], "ok")
        self.assertTrue(report["atlas"].startswith("failed:"))
        backups = [e for e in self.entries() if "backup" in e["argv"]]
        self.assertEqual(len(backups), 2)

    def test_due_class_b_plan_exports_only_listed_databases_with_class_b_tags(self):
        plan = {
            "date": "2026-12-04",
            "cohort": 1,
            "databases": ["general-5", "general-18"],
            "excluded_class_a": ["atlas", "fleet-platform", "fleet-queue"],
            "class_b_total": 2,
            "cohorts": 14,
        }
        status, output, _ = self.run_plan(plan)
        self.assertEqual(status, 0)
        record = json.loads(output)
        self.assertEqual(record["date"], "2026-12-04")
        self.assertEqual(record["cohort"], 1)
        self.assertEqual(record["generated_at"], "2026-12-04T00:00:00Z")
        self.assertTrue(record["ok"])
        self.assertEqual(record["databases"], ["general-5", "general-18"])
        self.assertEqual(record["outcomes"], {"general-5": "ok", "general-18": "ok"})
        self.assertEqual(self.export_calls(), ["general-5", "general-18"])
        backups = [entry for entry in self.entries() if "backup" in entry["argv"]]
        self.assertEqual(len(backups), 2)
        self.assertEqual(
            {
                next(arg[3:] for arg in entry["argv"] if arg.startswith("db="))
                for entry in backups
            },
            {"general-5", "general-18"},
        )
        for entry in backups:
            self.assertIn("class-b", entry["argv"])
            self.assertIn("mesh=turso-mesh", entry["argv"])
        forget = next(
            entry["argv"] for entry in self.entries() if "forget" in entry["argv"]
        )
        self.assertIn("class-b", forget)
        self.assertNotIn("class-a", forget)

    def test_class_b_failure_is_recorded_and_successful_sibling_continues(self):
        plan = {
            "date": "2026-12-04",
            "cohort": 1,
            "databases": ["general-5", "general-18"],
            "excluded_class_a": ["atlas", "fleet-platform", "fleet-queue"],
            "class_b_total": 2,
            "cohorts": 14,
        }
        status, output, _ = self.run_plan(
            plan, extra_env={"FAKE_EXPORT_FAIL": "general-18"}
        )
        self.assertEqual(status, 1)
        record = json.loads(output)
        self.assertEqual(record["outcomes"]["general-5"], "ok")
        self.assertTrue(record["outcomes"]["general-18"].startswith("failed:"))
        self.assertFalse(record["ok"])
        self.assertEqual(self.export_calls(), ["general-5", "general-18"])
        backups = [entry for entry in self.entries() if "backup" in entry["argv"]]
        self.assertEqual(len(backups), 1)
        self.assertIn("db=general-5", backups[0]["argv"])

    def test_class_b_restic_failure_is_recorded_and_successful_sibling_continues(self):
        plan = {
            "date": "2026-12-04",
            "cohort": 1,
            "databases": ["general-5", "general-18"],
            "excluded_class_a": ["atlas", "fleet-platform", "fleet-queue"],
            "class_b_total": 2,
            "cohorts": 14,
        }
        status, output, _ = self.run_plan(
            plan, extra_env={"FAKE_RESTIC_FAIL": "db=general-18"}
        )
        self.assertEqual(status, 1)
        record = json.loads(output)
        self.assertEqual(record["outcomes"]["general-5"], "ok")
        self.assertTrue(record["outcomes"]["general-18"].startswith("failed:"))
        self.assertFalse(record["ok"])
        backups = [entry for entry in self.entries() if "backup" in entry["argv"]]
        self.assertEqual(len(backups), 2)
        self.assertEqual(self.export_calls(), ["general-5", "general-18"])

    def test_class_a_name_in_class_b_plan_is_rejected_before_external_commands(self):
        plan = {
            "date": "2026-12-04",
            "cohort": 1,
            "databases": ["atlas", "general-a"],
            "excluded_class_a": ["fleet-platform", "fleet-queue"],
            "class_b_total": 1,
            "cohorts": 14,
        }
        status, _, error = self.run_plan(plan)
        self.assertEqual(status, 2)
        self.assertIn("class-A database atlas is not allowed", error)
        self.assertEqual(self.export_calls(), [])
        self.assertEqual(self.entries(), [])

    def test_off_cohort_database_is_rejected_before_external_commands(self):
        plan = {
            "date": "2026-12-04",
            "cohort": 1,
            "databases": ["off-day-db"],
            "excluded_class_a": ["atlas", "fleet-platform", "fleet-queue"],
            "class_b_total": 1,
            "cohorts": 14,
        }
        status, _, error = self.run_plan(plan)
        self.assertEqual(status, 2)
        self.assertIn("database off-day-db is not assigned to due cohort 1", error)
        self.assertEqual(self.export_calls(), [])
        self.assertEqual(self.entries(), [])

    def test_runtime_stdin_inventory_builds_due_only_class_b_run(self):
        inventory = (
            "general-5\ngeneral-18\noff-day-db\natlas\nfleet-platform\nfleet-queue\n"
        )
        status, output, error = self.run_inventory(inventory, "2026-12-04")
        self.assertEqual(status, 0, error)
        record = json.loads(output)
        self.assertEqual(record["date"], "2026-12-04")
        self.assertEqual(record["cohort"], 1)
        self.assertEqual(record["class"], "B")
        self.assertEqual(record["databases"], ["general-18", "general-5"])
        self.assertEqual(
            record["excluded_class_a"], ["atlas", "fleet-platform", "fleet-queue"]
        )
        self.assertEqual(record["outcomes"], {"general-18": "ok", "general-5": "ok"})
        self.assertEqual(self.export_calls(), ["general-18", "general-5"])
        backups = [entry for entry in self.entries() if "backup" in entry["argv"]]
        self.assertEqual(len(backups), 2)
        self.assertTrue(all("class-b" in entry["argv"] for entry in backups))

    def test_runtime_file_inventory_uses_the_same_cohort_plan(self):
        status, output, error = self.run_inventory(
            "general-5\noff-day-db\natlas\n", "2026-12-04", file_input=True
        )
        self.assertEqual(status, 0, error)
        record = json.loads(output)
        self.assertEqual(record["databases"], ["general-5"])
        self.assertEqual(record["outcomes"], {"general-5": "ok"})
        self.assertEqual(record["excluded_class_a"], ["atlas"])
        self.assertEqual(self.export_calls(), ["general-5"])

    def test_runtime_inventory_requires_a_date_before_external_commands(self):
        status, _, error = self.run_inventory("general-5\n")
        self.assertEqual(status, 2)
        self.assertIn("--inventory requires --date", error)
        self.assertEqual(self.export_calls(), [])
        self.assertEqual(self.entries(), [])


if __name__ == "__main__":
    unittest.main()
