import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from atlas_ingestion_zone_guard import *


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(judge_ingest("own", "full-text", ratified=True)[0], "ok")

    def test_1(self):
        self.assertEqual(judge_ingest("external-public", "metadata")[0], "ok")

    def test_2(self):
        self.assertEqual(judge_ingest("external-public", "full-text")[0], "unratified")

    def test_3(self):
        self.assertEqual(
            judge_ingest(
                "external-participated", "full-text", redistribute=True, ratified=True
            )[0],
            "redistribution",
        )

    def test_4(self):
        self.assertEqual(
            judge_ingest("external-public", "snippet", ratified=True)[0], "private-only"
        )

    def test_5(self):
        self.assertEqual(judge_ingest("mars", "metadata")[0], "unknown-zone")

    def test_6(self):
        self.assertEqual(judge_ingest("own", "raw")[0], "unknown-kind")

    def test_7(self):
        self.assertEqual(
            judge_ingest("external-participated", "metadata", redistribute=True)[0],
            "ok",
        )


if __name__ == "__main__":
    unittest.main()
