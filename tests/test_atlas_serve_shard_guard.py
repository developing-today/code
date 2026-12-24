import sys, unittest, pathlib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import atlas_serve_shard_guard as m


class T(unittest.TestCase):
    def test_self(self):
        m.self_check()

    def test_good(self):
        self.assertEqual(m.audit(m.good()) == [], True)

    def test_empty(self):
        self.assertEqual(m.audit({}) == [], False)

    def test_not_config(self):
        self.assertEqual(m.audit({**m.good(), "behind_config": False}) == [], False)

    def test_no_rediscovery(self):
        self.assertEqual(m.audit({**m.good(), "rediscovery": "restart"}) == [], False)

    def test_restart_new(self):
        self.assertEqual(
            m.audit({**m.good(), "restart_required_for_new_shards": True}) == [], False
        )

    def test_no_cache_key(self):
        self.assertEqual(
            m.audit({**m.good(), "snapshot_id_in_cache_key": False}) == [], False
        )

    def test_secret_replica(self):
        self.assertEqual(
            m.audit({**m.good(), "replica_tiers": ["secret"]}) == [], False
        )

    def test_standalone_broken(self):
        self.assertEqual(
            m.audit({**m.good(), "standalone_shards_path": False}) == [], False
        )


if __name__ == "__main__":
    unittest.main()
