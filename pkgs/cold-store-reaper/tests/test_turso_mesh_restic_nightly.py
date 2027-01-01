"""Oracle tests for the repo-shipped class-B daily composition.

The integration oracle is the real cohort planner/Restic runner fed by
fake Turso, exporter, compressor, and Restic executables. It proves that
only the due non-class-A cohort reaches export and snapshot commands, and
that the emitted run record carries the scheduler date, cohort, and each
database outcome. No live Turso or R2 endpoint is used.
"""

import importlib.util
import json
import os
import subprocess
import tempfile
import unittest
from datetime import date
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = ROOT.parents[1]
SCRIPT = ROOT / "scripts" / "turso-mesh-restic-class-b-daily.sh"
RUNNER = ROOT / "scripts" / "turso-mesh-restic-runner.py"
PLANNER_PATH = ROOT / "scripts" / "turso-mesh-cohorts.py"
SERVICE = (
    REPO_ROOT
    / "infra"
    / "turso-mesh-backup"
    / "systemd"
    / "turso-mesh-restic-class-b.service"
)
TIMER = (
    REPO_ROOT
    / "infra"
    / "turso-mesh-backup"
    / "systemd"
    / "turso-mesh-restic-class-b.timer"
)
SCHEDULE_REGISTRY = REPO_ROOT / "doc" / "fleet-schedule-registry.md"
DAY = "2026-12-04"


def load_planner():
    spec = importlib.util.spec_from_file_location(
        "turso_mesh_cohorts_test", PLANNER_PATH
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


PLANNER = load_planner()


def cohort_names(day):
    due_cohort = PLANNER.cohort_for_date(date.fromisoformat(day))
    due = []
    other = None
    for number in range(10000):
        name = "test-db-%d" % number
        cohort = PLANNER.cohort_of(name)
        if cohort == due_cohort and len(due) < 2:
            due.append(name)
        elif cohort != due_cohort and other is None:
            other = name
        if len(due) == 2 and other is not None:
            break
    return due_cohort, due, other


def write_executable(path, source):
    path.write_text(source, encoding="utf-8")
    path.chmod(0o755)
    return path


class TursoMeshResticNightlyTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="turso-mesh-class-b-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.turso_log = self.root / "turso.log"
        self.platform_log = self.root / "platform.log"
        self.export_log = self.root / "export.log"
        self.restic_log = self.root / "restic.log"
        self.inventory = ["atlas", "fleet-platform", "fleet-queue"]
        self.cohort, self.due, self.not_due = cohort_names(DAY)
        self.inventory.extend(self.due)
        self.inventory.append(self.not_due)
        write_executable(
            self.bin / "curl",
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "from pathlib import Path\n"
            "assert sys.argv[1:] == ['--disable', '--config', '-', '-fsS', '--max-time', '60', 'https://api.turso.tech/v1/organizations/fixture-org/databases']\n"
            "assert sys.stdin.read() == 'header = \"Authorization: Bearer test-only-platform-token\"\\n'\n"
            "Path(os.environ['PLATFORM_LOG']).write_text('inventory only')\n"
            "if os.environ.get('PLATFORM_FAIL'):\n"
            "    raise SystemExit(22)\n"
            "print(os.environ.get('PLATFORM_PAYLOAD', json.dumps({'databases': [{'Name': name} for name in os.environ['TURSO_DB_NAMES'].splitlines()]})))\n",
        )
        self.env = os.environ.copy()
        self.env.update(
            {
                "TURSO_BIN": str(
                    write_executable(
                        self.bin / "turso",
                        "#!/usr/bin/env bash\n"
                        "set -euo pipefail\n"
                        'printf \'%s\\n\' "$*" >> "$TURSO_LOG"\n'
                        "printf 'NAME LOCATIONS URL\\n'\n"
                        "while IFS= read -r db; do\n"
                        '  printf \'%s loc (primary) libsql://%s.turso.io\\n\' "$db" "$db"\n'
                        'done <<< "$TURSO_DB_NAMES"\n',
                    )
                ),
                "TURSO_LOG": str(self.turso_log),
                "PLATFORM_LOG": str(self.platform_log),
                "TURSO_ORG": "fixture-org",
                "TURSO_DB_NAMES": "\n".join(self.inventory),
                "TURSO_MESH_RESTIC_RUNNER": str(RUNNER),
                "TURSO_MESH_EXPORT_ONE": str(
                    write_executable(
                        self.bin / "export-one",
                        "#!/usr/bin/env python3\n"
                        "import argparse, os, sqlite3\n"
                        "from pathlib import Path\n"
                        "parser = argparse.ArgumentParser()\n"
                        "parser.add_argument('--class', dest='mesh_class', required=True)\n"
                        "parser.add_argument('--db', required=True)\n"
                        "parser.add_argument('--dump', required=True)\n"
                        "parser.add_argument('--sqlite', required=True)\n"
                        "args = parser.parse_args()\n"
                        "if os.environ.get('EXPORT_STDOUT'):\n"
                        "    print(os.environ['EXPORT_STDOUT'])\n"
                        "if args.mesh_class != 'b':\n"
                        "    raise SystemExit(3)\n"
                        "if args.db == os.environ.get('FAIL_EXPORT_DB'):\n"
                        "    raise SystemExit(7)\n"
                        "with open(os.environ['EXPORT_LOG'], 'a', encoding='utf-8') as log:\n"
                        "    log.write(args.db + '\\n')\n"
                        "Path(args.dump).write_text('fixture dump for ' + args.db + '\\n', encoding='utf-8')\n"
                        "with sqlite3.connect(args.sqlite) as db:\n"
                        "    db.execute('create table fixture (name text)')\n"
                        "    db.execute('insert into fixture values (?)', (args.db,))\n",
                    )
                ),
                "EXPORT_LOG": str(self.export_log),
                "RESTIC_BIN": str(
                    write_executable(
                        self.bin / "restic",
                        "#!/usr/bin/env bash\n"
                        "set -euo pipefail\n"
                        "if [[ -n ${RESTIC_STDOUT:-} ]]; then printf '%s\\n' \"$RESTIC_STDOUT\"; fi\n"
                        'printf \'%s\\n\' "$*" >> "$RESTIC_LOG"\n',
                    )
                ),
                "RESTIC_LOG": str(self.restic_log),
                "TURSO_MESH_RESTIC_COMPRESS_CMD": "cat",
                "TURSO_MESH_RESTIC_WORK_DIR": str(self.root / "runner-work"),
                "TURSO_MESH_RESTIC_RUN_RECORD": str(
                    self.root / "class-b-last-run.json"
                ),
                "TURSO_MESH_RESTIC_LAST_SUCCESS_RECORD": str(
                    self.root / "class-b-last-success.json"
                ),
                "TURSO_MESH_RESTIC_REPOSITORY": "r2:test-only-repository",
                "TURSO_MESH_RESTIC_PASSWORD_ENV": "TEST_RESTIC_PASSWORD",
                "TEST_RESTIC_PASSWORD": "test-only-secret-value",
                "TURSO_PLATFORM_API_TOKEN": "test-only-platform-token",
                "PATH": str(self.bin) + os.pathsep + os.environ.get("PATH", ""),
            }
        )

    def run_script(self, *args):
        return subprocess.run(
            [str(SCRIPT), *args],
            check=False,
            capture_output=True,
            text=True,
            env=self.env,
        )

    def test_daily_composition_snapshots_only_the_due_non_class_a_cohort(self):
        result = self.run_script("--date", DAY)
        self.assertEqual(result.returncode, 0, result.stderr)
        record = json.loads(result.stdout)
        persisted = json.loads(
            Path(self.env["TURSO_MESH_RESTIC_RUN_RECORD"]).read_text(encoding="utf-8")
        )
        self.assertEqual(persisted, record)
        self.assertEqual(record["date"], DAY)
        self.assertEqual(record["cohort"], self.cohort)
        self.assertEqual(record["class"], "B")
        self.assertTrue(record["ok"], record)
        self.assertEqual(
            set(record["excluded_class_a"]),
            {"atlas", "fleet-platform", "fleet-queue"},
        )
        self.assertEqual(set(record["outcomes"]), set(self.due))
        self.assertEqual(set(record["outcomes"].values()), {"ok"})
        self.assertEqual(
            {line.strip() for line in self.export_log.read_text().splitlines()},
            set(self.due),
        )
        restic_calls = self.restic_log.read_text().splitlines()
        backup_calls = [line for line in restic_calls if " backup " in " " + line + " "]
        self.assertEqual(len(backup_calls), len(self.due), restic_calls)
        for db in self.due:
            self.assertTrue(
                any("db=" + db in line and "class-b" in line for line in backup_calls)
            )
        self.assertTrue(
            any(
                line.strip() == "db list"
                for line in self.turso_log.read_text().splitlines()
            )
        )

    def test_removed_due_database_is_persisted_for_watchdog(self):
        # The name is in Turso's initial inventory but the fake exporter
        # returns 7, simulating removal before its due-cohort export.
        # Oracle: the atomic receipt equals stdout and keeps the failed
        # database identity/reason instead of preserving the old success.
        failed_db = self.due[0]
        record_path = self.root / "watchdog" / "class-b-last-run.json"
        self.env["FAIL_EXPORT_DB"] = failed_db
        self.env["TURSO_MESH_RESTIC_RUN_RECORD"] = str(record_path)
        record_path.parent.mkdir(parents=True)
        record_path.write_text('{"class":"B","ok":true}', encoding="utf-8")

        result = self.run_script("--date", DAY)

        self.assertEqual(result.returncode, 1, result.stderr)
        record = json.loads(record_path.read_text(encoding="utf-8"))
        self.assertEqual(json.loads(result.stdout), record)
        self.assertFalse(record["ok"])
        self.assertIn(failed_db, record["outcomes"])
        self.assertIn("failed:", record["outcomes"][failed_db])
        self.assertTrue(all(record["outcomes"][db] == "ok" for db in self.due[1:]))

    def test_exporter_and_restic_progress_cannot_corrupt_run_record(self):
        # Oracle: the runner's stdout is exactly one JSON record even when
        # exporters and Restic emit human progress; progress stays on stderr.
        self.env["EXPORT_STDOUT"] = "fake exporter progress"
        self.env["RESTIC_STDOUT"] = "fake restic progress"

        result = self.run_script("--date", DAY)

        self.assertEqual(result.returncode, 0, result.stderr)
        record = json.loads(result.stdout)
        self.assertTrue(record["ok"], record)
        self.assertIn("fake exporter progress", result.stderr)
        self.assertIn("fake restic progress", result.stderr)

    def test_success_history_accumulates_across_daily_cohorts(self):
        # Oracle: successful due-cohort outcomes advance only those database
        # timestamps; other in-scope databases retain their prior timestamp,
        # and unseen databases remain explicitly unsnapshotted.
        next_day = (
            date.fromisoformat(DAY)
            .fromordinal(date.fromisoformat(DAY).toordinal() + 1)
            .isoformat()
        )
        next_cohort, next_due, _ = cohort_names(next_day)
        inventory = sorted(set(self.inventory + next_due))
        self.env["TURSO_DB_NAMES"] = "\n".join(inventory)
        class_b_inventory = set(inventory) - {"atlas", "fleet-platform", "fleet-queue"}

        first = self.run_script("--date", DAY)
        self.assertEqual(first.returncode, 0, first.stderr)
        first_record = json.loads(first.stdout)
        path = Path(self.env["TURSO_MESH_RESTIC_LAST_SUCCESS_RECORD"])
        state = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(state["class"], "B")
        self.assertEqual(set(state["databases"]), class_b_inventory)
        for db in self.due:
            self.assertEqual(
                state["databases"][db]["last_success_at"],
                first_record["generated_at"],
            )
        for db in class_b_inventory - set(self.due):
            self.assertIsNone(state["databases"][db]["last_success_at"])
        self.assertNotIn("atlas", state["databases"])

        failed_db = self.due[0]
        self.env["FAIL_EXPORT_DB"] = failed_db
        failed = self.run_script("--date", DAY)
        self.assertEqual(failed.returncode, 1, failed.stderr)
        failed_record = json.loads(failed.stdout)
        failure_state = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(
            failure_state["databases"][failed_db]["last_success_at"],
            first_record["generated_at"],
        )
        for db in set(self.due) - {failed_db}:
            self.assertEqual(
                failure_state["databases"][db]["last_success_at"],
                failed_record["generated_at"],
            )
        del self.env["FAIL_EXPORT_DB"]

        self.assertNotEqual(next_cohort, self.cohort)
        second = self.run_script("--date", next_day)
        self.assertEqual(second.returncode, 0, second.stderr)
        second_record = json.loads(second.stdout)
        state = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(set(state["databases"]), class_b_inventory)
        for db in class_b_inventory - set(second_record["databases"]):
            self.assertEqual(
                state["databases"][db]["last_success_at"],
                failure_state["databases"][db]["last_success_at"],
            )
        for db in second_record["databases"]:
            self.assertEqual(
                state["databases"][db]["last_success_at"],
                second_record["generated_at"],
            )

    def test_unknown_argument_is_rejected_before_runtime_inventory(self):
        result = self.run_script("--date", DAY, "--unrecognized")
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("unexpected argument", result.stderr)
        self.assertFalse(self.turso_log.exists(), "invalid CLI must not call Turso")
        self.assertFalse(Path(self.env["TURSO_MESH_RESTIC_RUN_RECORD"]).exists())

    def test_invalid_calendar_date_is_rejected_before_runtime_inventory(self):
        result = self.run_script("--date", "2026-99-99")
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("valid calendar date", result.stderr)
        self.assertFalse(self.turso_log.exists(), "invalid date must not call Turso")

    def test_today_supplies_the_runtime_date_to_the_cohort_runner(self):
        expected_day = subprocess.run(
            ["date", "-u", "+%F"],
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()
        result = self.run_script("--today")
        self.assertEqual(result.returncode, 0, result.stderr)
        record = json.loads(result.stdout)
        self.assertEqual(record["date"], expected_day)

    def test_drive_only_rejects_retired_r2_before_export(self):
        result = self.run_script("--date", DAY, "--drive-only")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("requires dedicated backup Drive", result.stderr)
        self.assertFalse(self.turso_log.exists())
        self.assertFalse(self.restic_log.exists())

    def test_scheduled_flags_write_only_dedicated_drive_and_defer_retention(self):
        self.env["TURSO_MESH_RESTIC_REPOSITORY"] = "rclone:backupdrive:private"
        result = self.run_script("--date", DAY, "--drive-only", "--no-retention")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(self.platform_log.exists())
        self.assertFalse(self.turso_log.exists())
        record = json.loads(result.stdout)
        self.assertEqual(set(record["databases"]), set(self.due))
        calls = self.restic_log.read_text().splitlines()
        self.assertEqual(len(calls), len(self.due))
        for call in calls:
            self.assertIn("--repo rclone:backupdrive:private backup", call)
            self.assertNotIn(" forget ", call)

    def test_scheduled_inventory_rejects_bad_payload_before_export(self):
        self.env["TURSO_MESH_RESTIC_REPOSITORY"] = "rclone:backupdrive:private"
        for payload in (
            "not JSON",
            '{"error":"unauthorized"}',
            '{"databases":[]}',
            '{"databases":[{"Name":"one"},{"Name":"one"}]}',
            '{"databases":[{"Name":"one\\ntwo"}]}',
            '{"databases":[{}]}',
        ):
            with self.subTest(payload=payload):
                self.env["PLATFORM_PAYLOAD"] = payload
                result = self.run_script("--date", DAY, "--drive-only")
                self.assertNotEqual(result.returncode, 0, result.stderr)
                self.assertIn("invalid Platform API database inventory", result.stderr)
                self.assertFalse(self.export_log.exists())
                self.assertFalse(self.restic_log.exists())
                self.assertFalse(self.turso_log.exists())
                self.assertNotIn("test-only-platform-token", result.stderr)

    def test_scheduled_inventory_http_failure_does_not_fall_back_to_cli(self):
        self.env["TURSO_MESH_RESTIC_REPOSITORY"] = "rclone:backupdrive:private"
        self.env["PLATFORM_FAIL"] = "1"
        result = self.run_script("--date", DAY, "--drive-only")
        self.assertNotEqual(result.returncode, 0, result.stderr)
        self.assertIn("Platform API inventory failed", result.stderr)
        self.assertFalse(self.export_log.exists())
        self.assertFalse(self.restic_log.exists())
        self.assertFalse(self.turso_log.exists())

    def test_daily_timer_matches_repo_schedule_registry(self):
        service_text = SERVICE.read_text(encoding="utf-8")
        timer_text = TIMER.read_text(encoding="utf-8")
        registry_text = SCHEDULE_REGISTRY.read_text(encoding="utf-8")
        row = next(
            line
            for line in registry_text.splitlines()
            if "`turso-mesh-restic-class-b.timer`" in line
        )
        self.assertIn("turso-mesh-restic-class-b-daily.sh --today", service_text)
        self.assertIn("OnCalendar=*-*-* 06:10:00", timer_text)
        self.assertIn("RandomizedDelaySec=30m", timer_text)
        self.assertIn("turso-mesh-restic-class-b.service", row)
        self.assertIn("OnCalendar=*-*-* 06:10:00", row)
        self.assertIn("RandomizedDelaySec=30m", row)


if __name__ == "__main__":
    unittest.main()
