import sys, unittest, pathlib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import atlas_shard_fanout_guard as m


class T(unittest.TestCase):
    def test_self(self):
        m.self_check()

    def test_good(self):
        self.assertEqual(m.audit(m.good()) == [], True)

    def test_empty(self):
        self.assertEqual(m.audit({}) == [], False)

    def test_secret_default(self):
        self.assertEqual(
            m.audit(
                {
                    **m.good(),
                    "shards": m.good()["shards"]
                    + [{"name": "s", "tier": "secret", "chunks": 1}],
                }
            )
            == [],
            False,
        )

    def test_secret_explicit(self):
        self.assertEqual(
            m.audit(
                {
                    **m.good(),
                    "secret_token_explicit": True,
                    "shards": m.good()["shards"]
                    + [{"name": "s", "tier": "secret", "chunks": 1}],
                }
            )
            == [],
            True,
        )

    def test_serial(self):
        self.assertEqual(m.audit({**m.good(), "parallel": False}) == [], False)

    def test_bad_merge(self):
        self.assertEqual(m.audit({**m.good(), "merge": "insertion"}) == [], False)

    def test_no_snapshot_counts(self):
        self.assertEqual(
            m.audit({**m.good(), "snapshot_id_inputs": ["shard_set"]}) == [], False
        )

    def test_secret_replicated(self):
        self.assertEqual(m.audit({**m.good(), "secret_replicated": True}) == [], False)


if __name__ == "__main__":
    unittest.main()
