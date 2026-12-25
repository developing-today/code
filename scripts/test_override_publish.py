#!/usr/bin/env python3
"""Atomic publication oracles for concurrent override-ledger writers.

A multiprocessing barrier releases competing processes together; a second
barrier pauses a fully-written private temp before publication so readers can
prove no partial .json appears. Arguments: none (unittest owns test selection).
Run: python3 -I scripts/test_override_publish.py
"""

import importlib.util
import json
import multiprocessing
import pathlib
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "override_ledger", HERE / "override_ledger.py"
)
ledger = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ledger)


def record(reason="fixture", *, name="fleet-queue-broker.service"):
    return {
        "changed": {"kind": "unit", "name": name},
        "host": "amd-6",
        "user": "user",
        "path": "/home/user/.config/systemd/user/fleet-queue-broker.service",
        "reason": reason,
        "issue": "#18342",
        "timestamp": "2026-12-03T06:54:00Z",
        "probe": {"kind": "version", "target": "fixture", "expected": "active"},
    }


def publish_worker(directory, value, barrier, results):
    def before_publish(_temp_path, _target):
        # Both complete payloads exist privately before either no-replace link.
        barrier.wait(timeout=10)

    try:
        path = ledger.append_record(
            pathlib.Path(directory), value, _before_publish=before_publish
        )
        results.put(("ok", path.name, value["reason"]))
    except ledger.LedgerError as exc:
        results.put(("error", str(exc), value["reason"]))


def paused_writer(directory, value, ready, release, results):
    def before_publish(temp_path, target):
        ready.set()
        if not release.wait(10):
            raise RuntimeError("reader test release timed out")

    try:
        path = ledger.append_record(
            pathlib.Path(directory), value, _before_publish=before_publish
        )
        results.put(("ok", path.name))
    except Exception as exc:
        results.put(("error", repr(exc)))


class AtomicPublicationTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.directory = pathlib.Path(self.tmp.name) / "ledger"
        self.directory.mkdir()
        self.ctx = multiprocessing.get_context("fork")

    def run_writers(self, values):
        barrier = self.ctx.Barrier(len(values))
        results = self.ctx.Queue()
        workers = [
            self.ctx.Process(
                target=publish_worker,
                args=(str(self.directory), value, barrier, results),
            )
            for value in values
        ]
        for worker in workers:
            worker.start()
        for worker in workers:
            worker.join(10)
            if worker.is_alive():
                worker.terminate()
                worker.join()
                self.fail("writer did not finish")
            self.assertEqual(worker.exitcode, 0)
        return [results.get(timeout=2) for _ in workers]

    def test_same_key_race_has_one_complete_winner_without_overwrite(self):
        outcomes = self.run_writers([record("first"), record("second")])
        self.assertEqual([row[0] for row in outcomes].count("ok"), 1)
        self.assertEqual([row[0] for row in outcomes].count("error"), 1)
        files = list(self.directory.glob("*.json"))
        self.assertEqual(len(files), 1)
        content = json.loads(files[0].read_text())
        winner = next(row[2] for row in outcomes if row[0] == "ok")
        self.assertEqual(content["reason"], winner)
        self.assertEqual(
            next(row[1] for row in outcomes if row[0] == "error"),
            f"ledger entry already exists: {files[0].name}",
        )
        self.assertEqual(list(self.directory.glob("*.tmp")), [])

    def test_distinct_keys_both_survive_concurrent_publication(self):
        outcomes = self.run_writers(
            [record("first", name="service-a"), record("second", name="service-b")]
        )
        self.assertEqual([row[0] for row in outcomes], ["ok", "ok"])
        loaded = ledger.load_ledger(self.directory)
        self.assertEqual({item["reason"] for item in loaded}, {"first", "second"})
        self.assertEqual(len(list(self.directory.glob("*.json"))), 2)

    def test_reader_never_sees_partial_json_before_atomic_publish(self):
        ready = self.ctx.Event()
        release = self.ctx.Event()
        results = self.ctx.Queue()
        worker = self.ctx.Process(
            target=paused_writer,
            args=(str(self.directory), record("whole"), ready, release, results),
        )
        worker.start()
        try:
            self.assertTrue(ready.wait(10), "writer did not reach pre-publish barrier")
            self.assertEqual(list(self.directory.glob("*.json")), [])
            self.assertEqual(len(list(self.directory.glob("*.tmp"))), 1)
            release.set()
            worker.join(10)
            self.assertFalse(worker.is_alive())
            self.assertEqual(worker.exitcode, 0)
            self.assertEqual(results.get(timeout=2)[0], "ok")
            self.assertEqual(ledger.load_ledger(self.directory)[0]["reason"], "whole")
        finally:
            release.set()
            if worker.is_alive():
                worker.terminate()
                worker.join()

    def test_publication_collision_retains_winner_and_cleans_only_private_temp(self):
        existing = ledger.append_record(self.directory, record("original"))

        def fail_link(source, target):
            raise FileExistsError(target)

        with self.assertRaisesRegex(ledger.LedgerError, "already exists"):
            ledger.append_record(self.directory, record("contender"), _link=fail_link)
        self.assertEqual(json.loads(existing.read_text())["reason"], "original")
        self.assertEqual(list(self.directory.glob("*.json")), [existing])
        self.assertEqual(list(self.directory.glob("*.tmp")), [])

    def test_directory_fsync_failure_does_not_claim_durable_success(self):
        calls = 0

        def fail_second_fsync(fd):
            nonlocal calls
            calls += 1
            if calls == 2:
                raise OSError("directory fsync unsupported")

        with self.assertRaisesRegex(
            ledger.LedgerError, "durability could not be confirmed"
        ):
            ledger.append_record(
                self.directory, record("published"), _fsync=fail_second_fsync
            )
        self.assertEqual(
            json.loads(next(self.directory.glob("*.json")).read_text())["reason"],
            "published",
        )
        self.assertEqual(list(self.directory.glob("*.tmp")), [])


if __name__ == "__main__":
    unittest.main()
