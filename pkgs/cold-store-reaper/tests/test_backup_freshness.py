#!/usr/bin/env python3
"""Oracle and property-based tests for cold-store backup freshness & deterministic archives.

Oracles:
- Reproduces the AUD-0904 / muse-meta.db.gz anomaly: distinct wall-clock gzip headers
  wrapping bit-for-bit identical SQLite payloads MUST be detected as frozen by both
  put_backup() freshness tracking and offline `backup-health --archive-dir`.
- Verifies sparse_collapse (<50% shrink), overdue, empty_payload, --static-db allowlist,
  corrupt gzip refusal before Drive upload, failed readback leaving meta clean,
  sync-manifest roundtrip, CLI --json/exit codes, and #3352 strict argument rejection.
- 250-trial randomized PBT checking streak, first_seen_at, peak_payload_bytes, and
  anomaly invariants over arbitrary upload histories.
"""

from __future__ import annotations

import gzip
import hashlib
import io
import json
import os
import random
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

REAPER_DIR = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REAPER_DIR))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import cold_store  # noqa: E402
from test_cold_store import ColdStoreTestBase  # noqa: E402


def make_gzip_bytes(payload: bytes, *, mtime: int) -> bytes:
    buf = io.BytesIO()
    with gzip.GzipFile(
        filename="muse-meta.db", mode="wb", fileobj=buf, mtime=mtime
    ) as fh:
        fh.write(payload)
    return buf.getvalue()


class TestBackupFreshnessCore(unittest.TestCase):
    def test_oracle_backup_source_from_filename(self) -> None:
        self.assertEqual(
            cold_store.backup_source_from_filename(
                "turso", "turso-20261224T100358Z-muse-meta.db.gz"
            ),
            "muse-meta",
        )
        self.assertEqual(
            cold_store.backup_source_from_filename(
                "d1", "d1-20261224T010203Z-fleet-platform.db.gz"
            ),
            "fleet-platform",
        )
        self.assertEqual(
            cold_store.backup_source_from_filename("turso", "muse-meta.db.gz"),
            "muse-meta",
        )
        self.assertEqual(
            cold_store.backup_source_from_filename(
                "d1", "cold-store-manifest-export.sql"
            ),
            "cold-store-manifest-export",
        )

    def test_oracle_reproduces_muse_meta_frozen_payload_with_varying_gzip_mtimes(
        self,
    ) -> None:
        payload = b"SQLite format 3\x00" + (b"muse-meta-frozen-row" * 128)
        expected_sha = hashlib.sha256(payload).hexdigest()
        with tempfile.TemporaryDirectory() as tmp:
            archive_dir = Path(tmp)
            # 10 consecutive daily snapshots with DIFFERENT outer gzip mtimes
            # (so compressed SHA-256 differs every day) and identical raw payload.
            base = datetime(2026, 12, 15, 10, 0, 0, tzinfo=timezone.utc)
            compressed_digests = set()
            for day in range(10):
                dt = base + timedelta(days=day)
                stamp = dt.strftime("%Y%m%dT%H%M%SZ")
                gz_bytes = make_gzip_bytes(payload, mtime=1794998414 + day * 86400)
                compressed_digests.add(hashlib.sha256(gz_bytes).hexdigest())
                (archive_dir / f"turso-{stamp}-muse-meta.db.gz").write_bytes(gz_bytes)
            self.assertEqual(len(compressed_digests), 10)

            records = cold_store.scan_backup_archive_dir(archive_dir, family="turso")
            self.assertEqual(len(records), 1)
            rec = records[0]
            self.assertEqual(rec["source"], "muse-meta")
            self.assertEqual(rec["last_payload_sha256"], expected_sha)
            self.assertEqual(rec["last_payload_bytes"], len(payload))
            self.assertEqual(rec["unchanged_streak"], 10)

            report = cold_store.evaluate_backup_health(
                records, now=base + timedelta(days=9, hours=4)
            )
            self.assertFalse(report["healthy"])
            self.assertEqual(report["anomaly_count"], 1)
            self.assertEqual(report["anomalies"][0]["issues"], ["frozen"])

            # Static DB allowlist suppresses frozen, keeps overdue/empty active.
            static_report = cold_store.evaluate_backup_health(
                records,
                now=base + timedelta(days=9, hours=4),
                static_dbs=frozenset({"muse-meta"}),
            )
            self.assertTrue(static_report["healthy"])
            overdue_static = cold_store.evaluate_backup_health(
                records,
                now=base + timedelta(days=12),
                static_dbs=frozenset({"muse-meta"}),
            )
            self.assertFalse(overdue_static["healthy"])
            self.assertEqual(overdue_static["anomalies"][0]["issues"], ["overdue"])

    def test_oracle_sparse_collapse_empty_payload_and_overdue(self) -> None:
        now = datetime(2026, 12, 24, 12, 0, 0, tzinfo=timezone.utc)
        rec = cold_store.update_freshness_record(
            None,
            family="turso",
            source="atlas",
            backup_name="turso-20261223T120000Z-atlas.db.gz",
            uploaded_at="2026-12-23T12:00:00Z",
            compressed_bytes=400,
            payload_bytes=1000,
            payload_sha256="a" * 64,
        )
        shrunk = cold_store.update_freshness_record(
            rec,
            family="turso",
            source="atlas",
            backup_name="turso-20261224T110000Z-atlas.db.gz",
            uploaded_at="2026-12-24T11:00:00Z",
            compressed_bytes=100,
            payload_bytes=400,  # 40% < 50% threshold
            payload_sha256="b" * 64,
        )
        report = cold_store.evaluate_backup_health([shrunk], now=now)
        self.assertEqual(report["anomalies"][0]["issues"], ["sparse_collapse"])

        empty = cold_store.update_freshness_record(
            None,
            family="turso",
            source="empty-db",
            backup_name="turso-20261220T000000Z-empty-db.db.gz",
            uploaded_at="2026-12-20T00:00:00Z",
            compressed_bytes=20,
            payload_bytes=0,
            payload_sha256=hashlib.sha256(b"").hexdigest(),
        )
        empty_report = cold_store.evaluate_backup_health(
            [empty], now=now, static_dbs=frozenset({"empty-db"})
        )
        self.assertEqual(
            empty_report["anomalies"][0]["issues"], ["empty_payload", "overdue"]
        )

    def test_reference_freshness_does_not_claim_physical_upload(self):
        first = cold_store.update_freshness_record(
            None,
            family="turso",
            source="atlas",
            backup_name="turso-20261223T120000Z-atlas.db.gz",
            uploaded_at="2026-12-23T12:00:00Z",
            compressed_bytes=400,
            payload_bytes=1000,
            payload_sha256="a" * 64,
        )
        ref = cold_store.update_reference_freshness_record(
            first,
            family="turso",
            source="atlas",
            backup_name="turso-20261230T120000Z-atlas.db.gz",
            verified_at="2026-12-30T12:00:00Z",
            payload_bytes=1000,
            payload_sha256="a" * 64,
        )
        self.assertEqual(ref["last_uploaded_at"], first["last_uploaded_at"])
        self.assertEqual(ref["last_compressed_bytes"], 400)
        self.assertEqual(ref["last_verified_at"], "2026-12-30T12:00:00Z")
        self.assertEqual(ref["first_seen_at"], first["first_seen_at"])
        self.assertEqual(ref["unchanged_streak"], 2)
        now = datetime(2026, 12, 30, 13, tzinfo=timezone.utc)
        report = cold_store.evaluate_backup_health([ref], now=now)
        self.assertEqual(report["anomalies"][0]["issues"], ["frozen"])
        self.assertEqual(report["sources"][0]["age_hours"], 1.0)
        self.assertEqual(report["sources"][0]["unchanged_days"], 7.0)
        self.assertTrue(
            cold_store.evaluate_backup_health(
                [ref], now=now, static_dbs=frozenset({"atlas"})
            )["healthy"]
        )
        physical = cold_store.update_freshness_record(
            ref,
            family="turso",
            source="atlas",
            backup_name="turso-20261231T120000Z-atlas.db.gz",
            uploaded_at="2026-12-31T12:00:00Z",
            compressed_bytes=401,
            payload_bytes=1001,
            payload_sha256="b" * 64,
        )
        self.assertEqual(physical["last_uploaded_at"], "2026-12-31T12:00:00Z")
        self.assertNotIn("last_verified_at", physical)
        self.assertEqual(physical["unchanged_streak"], 1)

    def test_reference_freshness_refuses_wrong_source_payload_and_time(self):
        first = cold_store.update_freshness_record(
            None,
            family="turso",
            source="atlas",
            backup_name="turso-20261223T120000Z-atlas.db.gz",
            uploaded_at="2026-12-23T12:00:00Z",
            compressed_bytes=400,
            payload_bytes=1000,
            payload_sha256="a" * 64,
        )
        valid = dict(
            family="turso",
            source="atlas",
            backup_name="turso-20261224T120000Z-atlas.db.gz",
            verified_at="2026-12-24T12:00:00Z",
            payload_bytes=1000,
            payload_sha256="a" * 64,
        )
        for changed in (
            dict(source="other"),
            dict(payload_bytes=1001),
            dict(payload_sha256="b" * 64),
            dict(backup_name="turso-20261224T120000Z-other.db.gz"),
            dict(verified_at="2026-12-24T11:00:00Z"),
            dict(
                verified_at="2026-12-23T12:00:00Z",
                backup_name="turso-20261223T120000Z-atlas.db.gz",
            ),
        ):
            with (
                self.subTest(changed=changed),
                self.assertRaises(cold_store.ColdStoreError),
            ):
                cold_store.update_reference_freshness_record(first, **(valid | changed))
        future = dict(first, last_verified_at="2026-12-25T12:00:00Z")
        report = cold_store.evaluate_backup_health(
            [future], now=datetime(2026, 12, 24, tzinfo=timezone.utc)
        )
        self.assertIn("overdue", report["anomalies"][0]["issues"])

    def test_pbt_250_freshness_sequences_preserve_invariants(self) -> None:
        rng = random.Random(20261224)
        base = datetime(2026, 11, 1, 0, 0, 0, tzinfo=timezone.utc)
        for _ in range(250):
            n_steps = rng.randint(1, 20)
            prev = None
            expected_streak = 0
            expected_first = None
            expected_peak = 0
            expected_prev_distinct = None
            last_sha = None
            last_size = None
            dt = base
            for step in range(n_steps):
                dt = dt + timedelta(hours=rng.randint(1, 48))
                iso = dt.isoformat().replace("+00:00", "Z")
                if prev is not None and rng.random() < 0.55:
                    sha = last_sha
                    nbytes = last_size
                else:
                    raw = f"{step}:{rng.randint(0, 100000)}".encode() * rng.randint(
                        0, 20
                    )
                    sha = hashlib.sha256(raw).hexdigest()
                    nbytes = len(raw)
                if prev is not None and sha == last_sha:
                    expected_streak += 1
                else:
                    if prev is not None:
                        expected_prev_distinct = last_size
                    expected_streak = 1
                    expected_first = iso
                expected_peak = max(expected_peak, nbytes)
                prev = cold_store.update_freshness_record(
                    prev,
                    family="turso",
                    source="pbt-db",
                    backup_name=f"turso-{dt.strftime('%Y%m%dT%H%M%SZ')}-pbt-db.db.gz",
                    uploaded_at=iso,
                    compressed_bytes=max(20, nbytes // 2),
                    payload_bytes=nbytes,
                    payload_sha256=sha,
                )
                last_sha = sha
                last_size = nbytes
                self.assertEqual(prev["unchanged_streak"], expected_streak)
                self.assertEqual(prev["first_seen_at"], expected_first)
                self.assertEqual(prev["peak_payload_bytes"], expected_peak)
                self.assertEqual(
                    prev["prev_distinct_payload_bytes"], expected_prev_distinct
                )

            check_now = dt + timedelta(hours=rng.randint(0, 72))
            report = cold_store.evaluate_backup_health([prev], now=check_now)
            self.assertEqual(report["total"], 1)
            self.assertEqual(
                report["healthy"],
                report["anomaly_count"] == 0,
            )
            src = report["sources"][0]
            self.assertEqual(src["healthy"], len(src["issues"]) == 0)
            if last_size == 0:
                self.assertIn("empty_payload", src["issues"])
            if (check_now - dt).total_seconds() / 3600.0 > 36.0:
                self.assertIn("overdue", src["issues"])
            if expected_streak >= 7:
                self.assertIn("frozen", src["issues"])


class TestBackupFreshnessIntegration(ColdStoreTestBase):
    def test_put_backup_refuses_corrupt_gzip_before_upload(self) -> None:
        bad_gz = self.write_src("muse-meta.db.gz", b"\x1f\x8bnot-a-valid-gzip-stream")
        with self.assertRaisesRegex(
            cold_store.ColdStoreError, "corrupt or truncated gzip"
        ):
            self.store.put_backup("turso", str(bad_gz))
        self.assertEqual(self.fake.files, {})
        self.assertEqual(self.fake.sessions, {})

    def test_failed_verification_does_not_update_freshness_meta(self) -> None:
        gz = self.write_src("muse-meta.db.gz", make_gzip_bytes(b"payload-1", mtime=100))
        real_http = cold_store.http_request

        def tamper_readback(method, url, headers=None, data=None, timeout=60):
            st, h, body = real_http(
                method, url, headers=headers, data=data, timeout=timeout
            )
            if method == "GET" and "md5Checksum" in url:
                info = json.loads(body)
                info["md5Checksum"] = "0" * 32
                return st, h, json.dumps(info).encode()
            return st, h, body

        with mock.patch.object(cold_store, "http_request", side_effect=tamper_readback):
            with self.assertRaisesRegex(
                cold_store.ColdStoreError, "verification mismatch"
            ):
                self.store.put_backup("turso", str(gz))

        conn = self.store.db()
        rows = conn.execute(
            "SELECT key FROM meta WHERE key LIKE ?",
            (f"{cold_store.BACKUP_FRESHNESS_META_PREFIX}%",),
        ).fetchall()
        conn.close()
        self.assertEqual(rows, [])

    def test_put_backup_tracks_streak_syncs_manifest_and_status_reports_it(
        self,
    ) -> None:
        payload = b"same-sqlite-bytes" * 64
        for mtime in (1000, 2000, 3000):
            gz = self.write_src(
                "muse-meta.db.gz", make_gzip_bytes(payload, mtime=mtime)
            )
            res = self.store.put_backup("turso", str(gz))
            self.assertEqual(res["source"], "muse-meta")
            self.assertEqual(res["payload_bytes"], len(payload))
            self.assertEqual(res["payload_sha256"], hashlib.sha256(payload).hexdigest())
        self.assertEqual(res["unchanged_streak"], 3)

        health = self.store.backup_health_data(max_unchanged_runs=3)
        self.assertFalse(health["healthy"])
        self.assertEqual(health["anomalies"][0]["source"], "muse-meta")
        self.assertIn("frozen", health["anomalies"][0]["issues"])

        status = self.store.status_data()
        self.assertEqual(status["backup_freshness"]["total"], 1)
        self.assertTrue(status["backup_freshness"]["healthy"])

        # Existing sync-manifest dry-run includes the new meta row with zero schema change.
        dry = self.store.sync_manifest(dry_run=True)
        self.assertGreaterEqual(dry["tables"]["meta"]["rows"], 4)

    def test_cli_backup_health_archive_dir_json_exit_codes_and_strict_args(
        self,
    ) -> None:
        script = REAPER_DIR / "cold_store.py"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            archive_dir = root / "archives"
            archive_dir.mkdir()
            now = datetime.now(timezone.utc)
            payload = b"cli-test-payload" * 32
            for idx in range(7):
                dt = now - timedelta(hours=(6 - idx) * 2)
                stamp = dt.strftime("%Y%m%dT%H%M%SZ")
                (archive_dir / f"turso-{stamp}-muse-meta.db.gz").write_bytes(
                    make_gzip_bytes(payload, mtime=1700000000 + idx)
                )

            # Frozen -> exit 1 with structured JSON
            proc = subprocess.run(
                [
                    sys.executable,
                    str(script),
                    "--home",
                    str(root / "home"),
                    "backup-health",
                    "--archive-dir",
                    str(archive_dir),
                    "--db",
                    "turso",
                    "--json",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 1, proc.stderr)
            report = json.loads(proc.stdout)
            self.assertEqual(report["anomaly_count"], 1)
            self.assertEqual(report["anomalies"][0]["issues"], ["frozen"])

            # Exempting via --static-db -> exit 0
            ok = subprocess.run(
                [
                    sys.executable,
                    str(script),
                    "--home",
                    str(root / "home"),
                    "backup-health",
                    "--archive-dir",
                    str(archive_dir),
                    "--db",
                    "turso",
                    "--static-db",
                    "muse-meta",
                    "--json",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(ok.returncode, 0, ok.stderr)
            self.assertTrue(json.loads(ok.stdout)["healthy"])

            # #3352 strict argument rejection before any I/O
            for bad_args in (
                ["backup-health", "--max-unchanged-runs", "0"],
                ["backup-health", "--min-size-ratio", "1.5"],
                ["backup-health", "--max-age-hours", "-1"],
                ["backup-health", "--bogus-flag"],
                ["backup-health", "--arch"],  # allow_abbrev=False
            ):
                bad = subprocess.run(
                    [
                        sys.executable,
                        str(script),
                        "--home",
                        str(root / "never-created"),
                        *bad_args,
                    ],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(
                    bad.returncode, 2, f"{bad_args}: {bad.stdout} {bad.stderr}"
                )
                self.assertFalse((root / "never-created").exists())


if __name__ == "__main__":
    unittest.main()
