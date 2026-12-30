import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from vectorization_pipeline_guard import VectorJob, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([VectorJob("c1")]), [])

    def test_no_provider(self):
        self.assertTrue(validate([VectorJob("c1", provider=None)]))

    def test_no_revision(self):
        self.assertTrue(validate([VectorJob("c1", revision=None)]))

    def test_unsigned(self):
        self.assertTrue(validate([VectorJob("c1", signed=False)]))

    def test_invalid(self):
        self.assertTrue(validate([VectorJob("c1", valid=False)]))

    def test_dup_stored(self):
        self.assertTrue(validate([VectorJob("c1", vectors_stored=2)]))

    def test_dup_job(self):
        self.assertTrue(validate([VectorJob("c1"), VectorJob("c1")]))

    def test_diff_version(self):
        self.assertEqual(
            validate([VectorJob("c1"), VectorJob("c1", revision="r2")]), []
        )


if __name__ == "__main__":
    unittest.main()
