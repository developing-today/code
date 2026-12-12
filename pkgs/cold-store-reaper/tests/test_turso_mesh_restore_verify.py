"""Class-A restore verification writes watchdog receipts only after manifest matches."""

import contextlib
import datetime
import importlib.util
import itertools
import json
import sqlite3
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = (
    Path(__file__).resolve().parents[1] / "scripts" / "turso-mesh-restore-verify.py"
)
SPEC = importlib.util.spec_from_file_location("turso_mesh_restore_verify", SCRIPT)
VERIFY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(VERIFY)


def matching_snapshots(argv, snapshots):
    """Oracle: Restic ORs repeated filters; tags within one filter are ANDed."""
    groups = [
        set(argv[i + 1].split(",")) for i, arg in enumerate(argv) if arg == "--tag"
    ]
    return [
        snapshot
        for snapshot in snapshots
        if not groups or any(group <= set(snapshot["tags"]) for group in groups)
    ]


class FakeRestic:
    def __init__(self, root, corrupt_db=None, corrupt_dump_db=None):
        self.snapshot_response_override = None
        self.root = Path(root)
        self.corrupt_db = corrupt_db
        self.corrupt_dump_db = corrupt_dump_db
        self.commands = []
        self.fixtures = {}
        self.snapshot_db = {}
        for db in VERIFY.CLASS_A_DATABASES:
            fixture = self.root / "fixtures" / db
            fixture.mkdir(parents=True)
            dump = fixture / f"{db}.sql"
            dump.write_text(
                f'CREATE TABLE sample(value TEXT); INSERT INTO sample VALUES ("{db}");\n'
            )
            sqlite_path = fixture / f"{db}.sqlite"
            with contextlib.closing(sqlite3.connect(sqlite_path)) as conn:
                conn.executescript(dump.read_text())
            manifest = VERIFY.CLASS_A.build_manifest_from_dump_file(
                db, str(sqlite_path), str(dump), "2026-12-05T00:00:00Z"
            )
            if db == corrupt_db:
                manifest["tables"][0]["rows"] += 1
            (fixture / "manifest.json").write_text(json.dumps(manifest))
            self.fixtures[db] = (dump, fixture / "manifest.json")
            self.snapshot_db[f"snapshot-{db}"] = db

    def __call__(self, argv, **kwargs):
        self.commands.append(argv)
        if "snapshots" in argv:
            snapshots = [
                {
                    "id": snapshot,
                    "time": "2026-12-05T00:00:00Z",
                    "hostname": "fixture-host",
                    "paths": ["/fixture"],
                    "tags": ["class-a", "mesh=turso-mesh", f"db={db}"],
                }
                for snapshot, db in self.snapshot_db.items()
            ]
            response = (
                self.snapshot_response_override
                if self.snapshot_response_override is not None
                else json.dumps(matching_snapshots(argv, snapshots))
            )
            return subprocess.CompletedProcess(argv, 0, response, "")
        if "restore" in argv:
            snapshot = argv[argv.index("restore") + 1]
            db = self.snapshot_db[snapshot]
            target = Path(argv[argv.index("--target") + 1]) / "restored" / db
            target.mkdir(parents=True)
            dump, manifest = self.fixtures[db]
            restored_dump = dump.read_bytes()
            if db == self.corrupt_dump_db:
                restored_dump += b"-- corrupted after restore\n"
            (target / f"{db}.sql.zst").write_bytes(restored_dump)
            (target / "manifest.json").write_bytes(manifest.read_bytes())
            return subprocess.CompletedProcess(argv, 0, "", "")
        if "zstd" in argv:
            kwargs["stdout"].write(kwargs["stdin"].read())
            return subprocess.CompletedProcess(argv, 0, "", "")
        if "sqlite3" in argv[0]:
            db_path = argv[-1]
            with contextlib.closing(sqlite3.connect(db_path)) as conn:
                conn.executescript(kwargs["stdin"].read().decode())
            return subprocess.CompletedProcess(argv, 0, "", "")
        raise AssertionError(f"unexpected command: {argv}")


class TursoMeshRestoreVerifyTests(unittest.TestCase):
    def run_verify(self, root, fake):
        return VERIFY.run_verify(
            store="r2",
            repo="fixture-repo",
            record_dir=Path(root) / "records",
            scratch_parent=Path(root) / "scratch",
            env={"RESTIC_PASSWORD": "fixture-password"},
            runner=fake,
            now="2026-12-05T01:00:00Z",
        )

    def test_missing_password_replaces_prior_success_without_subprocesses(self):
        # Oracle: a failed scheduled attempt replaces old success evidence for
        # its store, even when credentials fail before any restore can start.
        for store, password_env in itertools.product(
            VERIFY.STORES, ("RESTIC_PASSWORD", "MESH_TEST_PASSWORD")
        ):
            with (
                self.subTest(store=store, password_env=password_env),
                tempfile.TemporaryDirectory() as tmp,
            ):
                fake = FakeRestic(tmp)
                records = Path(tmp) / "records"
                options = dict(
                    store=store,
                    repo="fixture-repo",
                    record_dir=records,
                    scratch_parent=Path(tmp) / "scratch",
                    password_env=password_env,
                    runner=fake,
                )
                code, successful = VERIFY.run_verify(
                    **options,
                    env={password_env: "fixture-password"},
                    now="2026-12-05T01:00:00Z",
                )
                self.assertEqual(code, 0)
                record = records / f"class-a.{store}.json"
                self.assertEqual(json.loads(record.read_text()), successful)
                fake.commands.clear()
                code, receipt = VERIFY.run_verify(
                    **options, env={}, now="2026-12-05T02:00:00Z"
                )
                self.assertEqual(code, 1)
                self.assertEqual(receipt["result"], "failed")
                self.assertEqual(receipt["store"], store)
                self.assertEqual(receipt["verified_at"], "2026-12-05T02:00:00Z")
                self.assertEqual(receipt["snapshots"], {})
                self.assertEqual(
                    receipt["detail"],
                    f"required password environment variable {password_env} is missing",
                )
                self.assertEqual(fake.commands, [])
                self.assertEqual(json.loads(record.read_text()), receipt)
                self.assertNotEqual(receipt, successful)

    def test_snapshot_selection_picks_global_latest_across_host_path_groups(self):
        # Oracle: Restic --latest 1 retains one record per host/path group;
        # select the greatest timezone-aware timestamp independent of order.
        older = "2026-12-04T23:30:00-02:00"
        newer = "2026-12-05T02:00:00Z"
        self.assertGreater(
            datetime.datetime.fromisoformat(newer.replace("Z", "+00:00")),
            datetime.datetime.fromisoformat(older),
        )
        for db in VERIFY.CLASS_A_DATABASES:
            candidates = [
                {
                    "id": f"older-{db}",
                    "time": older,
                    "hostname": "host-a",
                    "paths": ["/a"],
                },
                {
                    "id": f"newer-{db}",
                    "time": newer,
                    "hostname": "host-b",
                    "paths": ["/b"],
                },
                {
                    "id": f"tie-z-{db}",
                    "time": newer,
                    "hostname": "host-c",
                    "paths": ["/c"],
                },
            ]
            for ordered in itertools.permutations(candidates):

                def runner(argv, **kwargs):
                    return subprocess.CompletedProcess(argv, 0, json.dumps(ordered), "")

                with self.subTest(database=db, order=ordered[0]["id"]):
                    self.assertEqual(
                        VERIFY._latest_snapshot(
                            db, "fixture-repo", "restic", {}, runner
                        ),
                        f"tie-z-{db}",
                    )

    def test_malformed_snapshot_records_replace_prior_success_receipt(self):
        # Candidate times must be aware ISO timestamps; every candidate record
        # must be valid before selecting a global maximum.
        malformed = (
            (
                [{"id": "x", "time": "not-a-time", "hostname": "h", "paths": ["/"]}],
                "has an invalid timestamp",
            ),
            (
                [
                    {
                        "id": "x",
                        "time": "2026-12-05T02:00:00",
                        "hostname": "h",
                        "paths": ["/"],
                    }
                ],
                "timestamp has no timezone",
            ),
            (
                [
                    {
                        "id": "x",
                        "time": "0001-01-01T00:00:00+23:59",
                        "hostname": "h",
                        "paths": ["/"],
                    }
                ],
                "timestamp is out of range",
            ),
            (
                [
                    {
                        "id": "x",
                        "time": "2026-12-05T02:00:00Z",
                        "hostname": "h",
                        "paths": "/",
                    }
                ],
                "malformed snapshot record",
            ),
            (
                [{"time": "2026-12-05T02:00:00Z", "hostname": "h", "paths": ["/"]}],
                "malformed snapshot record",
            ),
            ([None], "malformed snapshot record"),
        )
        for records, expected_detail in malformed:
            with self.subTest(records=records), tempfile.TemporaryDirectory() as tmp:
                fake = FakeRestic(tmp)
                code, previous = self.run_verify(tmp, fake)
                self.assertEqual(code, 0)
                record_path = Path(tmp) / "records" / "class-a.r2.json"
                fake.snapshot_response_override = json.dumps(records)
                code, receipt = self.run_verify(tmp, fake)
                self.assertEqual(code, 1)
                self.assertEqual(receipt["result"], "failed")
                self.assertIn("database atlas:", receipt["detail"])
                self.assertIn(expected_detail, receipt["detail"])
                self.assertEqual(json.loads(record_path.read_text()), receipt)
                self.assertNotEqual(receipt, previous)

    def test_snapshot_selection_requires_every_identity_tag(self):
        # Exhaustive subset model: no proper subset of a DB's identity tags
        # may qualify, even when it contains unrelated tags from another DB.
        for db in VERIFY.CLASS_A_DATABASES:
            required = ("class-a", "mesh=turso-mesh", f"db={db}")
            snapshots = [
                {
                    "id": f"partial-{size}-{index}",
                    "time": "2026-12-05T00:00:00Z",
                    "hostname": "fixture-host",
                    "paths": ["/fixture"],
                    "tags": [*subset, "db=unrelated"],
                }
                for size in range(len(required))
                for index, subset in enumerate(itertools.combinations(required, size))
            ]
            snapshots.append(
                {
                    "id": "expected",
                    "time": "2026-12-05T00:00:00Z",
                    "hostname": "fixture-host",
                    "paths": ["/fixture"],
                    "tags": [*required, "extra=allowed"],
                }
            )

            def runner(argv, **kwargs):
                return subprocess.CompletedProcess(
                    argv, 0, json.dumps(matching_snapshots(argv, snapshots)), ""
                )

            with self.subTest(database=db):
                self.assertEqual(
                    VERIFY._latest_snapshot(db, "fixture-repo", "restic", {}, runner),
                    "expected",
                )

    def test_all_class_a_manifests_match_before_success_receipt(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakeRestic(tmp)
            code, receipt = self.run_verify(tmp, fake)

            self.assertEqual(code, 0)
            self.assertEqual(receipt["result"], "ok")
            self.assertEqual(receipt["leg"], "class-a")
            self.assertEqual(receipt["store"], "r2")
            self.assertEqual(set(receipt["snapshots"]), set(VERIFY.CLASS_A_DATABASES))
            stored = json.loads((Path(tmp) / "records" / "class-a.r2.json").read_text())
            self.assertEqual(stored, receipt)
            restore_commands = [cmd for cmd in fake.commands if "restore" in cmd]
            self.assertEqual(len(restore_commands), 3)
            self.assertTrue(all("--verify" in cmd for cmd in restore_commands))

    def test_invalid_manifest_json_shapes_replace_prior_success_receipt(self):
        # Oracle: an invalid export-manifest shape must fail closed and replace
        # persisted success evidence. Cover every JSON kind, including both
        # number representations; malformed objects exercise existing checks.
        invalid_shapes = (
            None,
            False,
            True,
            0,
            1.5,
            "",
            "manifest",
            [],
            ["tables"],
            {},
            {"exported_at": None, "tables": None},
        )
        for db, shape in itertools.product(VERIFY.CLASS_A_DATABASES, invalid_shapes):
            with (
                self.subTest(database=db, shape=shape),
                tempfile.TemporaryDirectory() as tmp,
            ):
                fake = FakeRestic(tmp)
                code, successful = self.run_verify(tmp, fake)
                self.assertEqual(code, 0)
                self.assertEqual(successful["result"], "ok")
                record = Path(tmp) / "records" / "class-a.r2.json"
                self.assertEqual(json.loads(record.read_text()), successful)

                fake.fixtures[db][1].write_text(json.dumps(shape))
                code, failed = self.run_verify(tmp, fake)

                self.assertEqual(code, 1)
                self.assertEqual(failed["result"], "failed")
                self.assertIn(db, failed["detail"])
                self.assertIn("manifest is unreadable", failed["detail"])
                self.assertNotIn(db, failed["snapshots"])
                self.assertEqual(json.loads(record.read_text()), failed)

    def test_nonnegative_integer_row_counts_match_restored_contents(self):
        # Oracle: SQLite COUNT(*) over generated tables, including an empty
        # table, agrees with the export manifest and remains valid evidence.
        for db, rows in itertools.product(VERIFY.CLASS_A_DATABASES, range(4)):
            with (
                self.subTest(database=db, rows=rows),
                tempfile.TemporaryDirectory() as tmp,
            ):
                fake = FakeRestic(tmp)
                dump, manifest_path = fake.fixtures[db]
                sql = "CREATE TABLE sample(value TEXT);\n" + (
                    "INSERT INTO sample VALUES ('fixture');\n" * rows
                )
                dump.write_text(sql)
                sqlite_path = dump.with_suffix(".sqlite")
                with contextlib.closing(sqlite3.connect(sqlite_path)) as conn:
                    conn.executescript("DROP TABLE sample;\n" + sql)
                manifest = VERIFY.CLASS_A.build_manifest_from_dump_file(
                    db, str(sqlite_path), str(dump), "2026-12-05T00:00:00Z"
                )
                self.assertEqual(manifest["tables"][0]["rows"], rows)
                manifest_path.write_text(json.dumps(manifest))

                code, receipt = self.run_verify(tmp, fake)
                self.assertEqual(code, 0)
                self.assertEqual(receipt["result"], "ok")
                self.assertEqual(
                    set(receipt["snapshots"]), set(VERIFY.CLASS_A_DATABASES)
                )

    def test_invalid_row_counts_replace_prior_success_receipt(self):
        # Oracle: manifest row counts are nonnegative JSON integers, never
        # booleans or floats (even though Python True == 1 and 1.0 == 1).
        # Exhaust the JSON type classes plus negative integer boundaries.
        invalid_counts = (True, False, 1.0, 0.0, -1, -(2**63), None, "1", [], {})
        for db, rows in itertools.product(VERIFY.CLASS_A_DATABASES, invalid_counts):
            with (
                self.subTest(database=db, rows=rows),
                tempfile.TemporaryDirectory() as tmp,
            ):
                fake = FakeRestic(tmp)
                code, successful = self.run_verify(tmp, fake)
                self.assertEqual(code, 0)
                record = Path(tmp) / "records" / "class-a.r2.json"
                self.assertEqual(json.loads(record.read_text()), successful)

                manifest_path = fake.fixtures[db][1]
                manifest = json.loads(manifest_path.read_text())
                manifest["tables"][0]["rows"] = rows
                manifest_path.write_text(json.dumps(manifest))
                fake.commands.clear()

                code, failed = self.run_verify(tmp, fake)
                self.assertEqual(code, 1)
                self.assertEqual(failed["result"], "failed")
                self.assertIn(f"database {db}:", failed["detail"])
                self.assertIn(
                    "row count must be a nonnegative integer", failed["detail"]
                )
                self.assertNotIn(db, failed["snapshots"])
                self.assertEqual(json.loads(record.read_text()), failed)
                # Reject before decompressing or rebuilding this database.
                self.assertEqual(
                    sum("zstd" in cmd for cmd in fake.commands),
                    list(VERIFY.CLASS_A_DATABASES).index(db),
                )

    def test_duplicate_manifest_tables_replace_prior_success_receipt(self):
        # Oracle: table identity is unique; a dict-based comparison must not
        # erase duplicate or contradictory evidence from the source manifest.
        for db in VERIFY.CLASS_A_DATABASES:
            with self.subTest(database=db), tempfile.TemporaryDirectory() as tmp:
                fake = FakeRestic(tmp)
                code, successful = self.run_verify(tmp, fake)
                self.assertEqual(code, 0)
                record = Path(tmp) / "records" / "class-a.r2.json"
                self.assertEqual(json.loads(record.read_text()), successful)

                _dump, manifest_path = fake.fixtures[db]
                manifest = json.loads(manifest_path.read_text())
                table = manifest["tables"][0]
                manifest["tables"].append(dict(table))
                manifest_path.write_text(json.dumps(manifest))

                code, failed = self.run_verify(tmp, fake)
                self.assertEqual(code, 1)
                self.assertEqual(failed["result"], "failed")
                self.assertIn(f"database {db}:", failed["detail"])
                self.assertIn("duplicate table entry sample", failed["detail"])
                self.assertNotIn(db, failed["snapshots"])
                self.assertEqual(json.loads(record.read_text()), failed)

    def test_manifest_mismatch_writes_failed_receipt_naming_database(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakeRestic(tmp, corrupt_db="fleet-platform")
            code, receipt = self.run_verify(tmp, fake)

            self.assertEqual(code, 1)
            self.assertEqual(receipt["result"], "failed")
            self.assertIn("fleet-platform", receipt["detail"])
            self.assertIn("row-count mismatch", receipt["detail"])
            stored = json.loads((Path(tmp) / "records" / "class-a.r2.json").read_text())
            self.assertEqual(stored["result"], "failed")

    def test_corrupted_restored_snapshot_is_named_in_failed_receipt(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakeRestic(tmp, corrupt_dump_db="atlas")
            code, receipt = self.run_verify(tmp, fake)

            self.assertEqual(code, 1)
            self.assertEqual(receipt["result"], "failed")
            self.assertIn("atlas", receipt["detail"])
            self.assertIn("dump SHA-256 mismatch", receipt["detail"])


if __name__ == "__main__":
    unittest.main()
