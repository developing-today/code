import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from atlas_query_record import (PROVENANCE_FIELDS, SCHEMA,
                                QueryRecordError, archive_growth,
                                cite_versions, register_version,
                                validate_record)

REC = {"schema": SCHEMA, "query_text": "atlas search",
       "parameters": {"k": 10, "exact": False},
       "disclosure_context": "owner",
       "provenance": {f: "v1" for f in PROVENANCE_FIELDS}}

class T(unittest.TestCase):
    def test_complete_record_admitted_verbatim(self):
        out = validate_record(REC)
        self.assertEqual(out["query_text"], "atlas search")
        self.assertEqual(out["parameters"], {"k": 10, "exact": False})
    def test_partial_provenance_refused(self):
        bad = {**REC, "provenance": {"search_tool_hash": "abc"}}
        with self.assertRaises(QueryRecordError):
            validate_record(bad)
        with self.assertRaises(QueryRecordError):
            validate_record({**REC, "parameters": None})
        with self.assertRaises(QueryRecordError):
            validate_record({**REC, "disclosure_context": ""})
    def test_unregistered_schema_version_refused(self):
        with self.assertRaises(QueryRecordError):
            validate_record(REC, registered_schema_versions={"v2"})
        ok = validate_record(REC, registered_schema_versions={"v1"})
        self.assertEqual(ok["provenance"]["schema_version"], "v1")
    def test_growth_model_and_ceiling(self):
        out = archive_growth(100, 1000, 9000, retention_days=30,
                             ceiling_bytes=10_000_000)
        self.assertEqual(out["bytes_per_day"], 1_000_000)
        self.assertEqual(out["retained_bytes"], 30_000_000)
        self.assertEqual(out["ceiling_breach"], 20_000_000)
    def test_forever_requires_recorded_decision(self):
        with self.assertRaises(QueryRecordError):
            archive_growth(100, 1000, 9000)
        out = archive_growth(100, 1000, 9000,
                             forever_decision_recorded=True)
        self.assertEqual(out["retention"], "forever")
        self.assertEqual(out["bytes_per_year"], 365_000_000)
    def test_version_registry_monotonic(self):
        reg = register_version({}, "schema", 1)
        reg = register_version(reg, "deploy", 7)
        with self.assertRaises(QueryRecordError):
            register_version(reg, "schema", 1)
        with self.assertRaises(QueryRecordError):
            register_version(reg, "deploy", 3)
    def test_answer_cites_versions(self):
        cited = cite_versions(REC, deploy_version=7)
        self.assertEqual(cited["deploy_version"], 7)
        self.assertEqual(cited["schema_version"], "v1")
        self.assertIn("corpus_watermark", cited)

if __name__ == "__main__":
    unittest.main()
