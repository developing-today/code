import importlib.util
import pathlib
import sys
import unittest

_spec = importlib.util.spec_from_file_location(
    "supabase_staging_reconcile",
    pathlib.Path(__file__).resolve().parents[1] / "supabase_staging_reconcile.py",
)
reconcile_mod = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = reconcile_mod
_spec.loader.exec_module(reconcile_mod)

KNOWN = "a" * 64
STRANDED = "5d38249dd92d15b07beb039e4933125a1cee00b50bd4a1b0167e670555c154e1"


def listing(**overrides):
    payload = {
        "manifest_sha256": [KNOWN],
        "final_sha256": [],
        "staging_objects": [],
        "incomplete_uploads": [],
        "now": "2026-11-01T12:00:00Z",
    }
    payload.update(overrides)
    return payload


class StagingReconcileTest(unittest.TestCase):
    def test_stranded_object_is_reported_never_accounted(self):
        # The #3860 shape: completed staging object in neither the
        # manifest nor the final objects may be the only copy.
        plan = reconcile_mod.reconcile(
            listing(
                staging_objects=[
                    {
                        "key": "pg/muse-dev/staging/f4b085ed.api.jsonl.zst",
                        "sha256": STRANDED,
                    },
                    {"key": "pg/muse-dev/staging/done.api.jsonl.zst", "sha256": KNOWN},
                ]
            )
        )
        self.assertEqual(
            plan["stranded_objects"],
            ["pg/muse-dev/staging/f4b085ed.api.jsonl.zst"],
        )
        self.assertEqual(
            plan["accounted_objects"],
            ["pg/muse-dev/staging/done.api.jsonl.zst"],
        )

    def test_object_without_hash_is_stranded(self):
        plan = reconcile_mod.reconcile(
            listing(staging_objects=[{"key": "staging/x", "sha256": None}])
        )
        self.assertEqual(plan["stranded_objects"], ["staging/x"])
        self.assertEqual(plan["accounted_objects"], [])

    def test_old_incomplete_uploads_abort_young_ones_survive(self):
        plan = reconcile_mod.reconcile(
            listing(
                incomplete_uploads=[
                    {
                        "key": "staging/old",
                        "upload_id": "u-old",
                        "initiated_at": "2026-10-26T00:00:00Z",
                    },
                    {
                        "key": "staging/young",
                        "upload_id": "u-young",
                        "initiated_at": "2026-11-01T11:00:00Z",
                    },
                ]
            )
        )
        self.assertEqual(
            plan["abort_uploads"],
            [{"key": "staging/old", "upload_id": "u-old"}],
        )

    def test_empty_staging_needs_no_action(self):
        plan = reconcile_mod.reconcile(listing())
        self.assertEqual(
            plan, {"abort_uploads": [], "stranded_objects": [], "accounted_objects": []}
        )

    def test_malformed_listing_fails_closed(self):
        bad_payloads = [
            listing(manifest_sha256=["not-a-hash"]),
            listing(staging_objects=[{"key": "staging/x", "sha256": "zz"}]),
            listing(staging_objects=[{"sha256": KNOWN}]),
            listing(
                staging_objects=[
                    {"key": "staging/x", "sha256": KNOWN},
                    {"key": "staging/x", "sha256": KNOWN},
                ]
            ),
            listing(
                incomplete_uploads=[
                    {"key": "staging/x", "initiated_at": "2026-10-26T00:00:00Z"}
                ]
            ),
            listing(
                incomplete_uploads=[
                    {
                        "key": "staging/x",
                        "upload_id": "u",
                        "initiated_at": "2026-10-26T00:00:00",
                    }
                ]
            ),
            listing(now="not-a-time"),
            listing(now=None),
        ]
        for payload in bad_payloads:
            with self.assertRaises(ValueError, msg=repr(payload)):
                reconcile_mod.reconcile(payload)

    def test_absurd_grace_window_fails_closed(self):
        for bad in (float("nan"), float("inf"), -1, 24 * 367):
            with self.assertRaises(ValueError, msg=repr(bad)):
                reconcile_mod.reconcile(listing(), grace_hours=bad)

    def test_future_initiated_upload_fails_closed(self):
        with self.assertRaises(ValueError):
            reconcile_mod.reconcile(
                listing(
                    incomplete_uploads=[
                        {
                            "key": "staging/x",
                            "upload_id": "u",
                            "initiated_at": "2026-11-02T00:00:00Z",
                        }
                    ]
                )
            )


if __name__ == "__main__":
    unittest.main()
