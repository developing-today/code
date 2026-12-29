import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from atlas_provenance_registry_guard import (
    check_chunk,
    check_corpus,
    check_import,
    check_resolution,
)


class AtlasProvenanceRegistryGuardTest(unittest.TestCase):
    def test_chunk_with_occurrences_passes(self):
        self.assertEqual(
            check_chunk(
                {
                    "chunk_id": "c1",
                    "occurrences": [
                        {"locator": "s1", "span": [0, 10], "observed_at": 1},
                        {"locator": "s2", "span": [5, 9], "observed_at": 2},
                    ],
                }
            ),
            [],
        )

    def test_chunk_without_occurrences_fails(self):
        self.assertIn(
            "c1:no-occurrences-recorded",
            check_chunk({"chunk_id": "c1", "occurrences": []}),
        )

    def test_dedup_never_drops_occurrences(self):
        chunk = {
            "chunk_id": "c1",
            "dedup_dropped_occurrences": True,
            "occurrences": [{"locator": "s", "observed_at": 1}],
        }
        self.assertIn("c1:dedup-dropped-occurrences", check_chunk(chunk))

    def test_bad_span_refused(self):
        chunk = {
            "chunk_id": "c1",
            "occurrences": [{"locator": "s", "span": [9, 2], "observed_at": 1}],
        }
        self.assertIn("c1:occurrence-bad-span", check_chunk(chunk))

    def test_cas_import(self):
        self.assertEqual(
            check_import({"cas_hash": "a" * 64, "normal_path": "extracts/x"}), []
        )
        self.assertIn(
            "cas-registry-missing-normal-path", check_import({"cas_hash": "a" * 64})
        )

    def test_repo_pin_import(self):
        self.assertEqual(
            check_import({"repo_pin": "developing-today/code@abc1234:doc/x.md"}), []
        )
        self.assertIn("import-not-content-addressed-or-pinned", check_import({}))

    def test_tar_member_resolution(self):
        res = {
            "kind": "section",
            "target": "t.tar#m",
            "span": [0, 5],
            "in_tar": True,
            "sidecar_index": True,
            "range_fetch": True,
        }
        self.assertEqual(check_resolution(res), [])
        res["range_fetch"] = False
        self.assertIn("tar-member-without-sidecar-range-fetch", check_resolution(res))

    def test_corpus_keeps_all_data(self):
        corpus = {"has_backup": True, "has_plain_extract": True}
        self.assertEqual(check_corpus(corpus), [])
        corpus["strips_data_to_save_space"] = True
        self.assertIn("strips-data-to-save-space", check_corpus(corpus))


if __name__ == "__main__":
    unittest.main()
