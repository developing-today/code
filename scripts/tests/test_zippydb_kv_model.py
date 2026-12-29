import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from zippydb_kv_model import Replica, read, write_allowed, mu_shard_batch

R = [Replica("a", 5, "v5"), Replica("b", 7, "v7"), Replica("c", 6, "v6")]


class T(unittest.TestCase):
    def test_lease_read_primary(self):
        r = read(R, primary="a", lease_valid=True, quorum=2)
        self.assertEqual((r["source"], r["value"]), ("primary-lease", "v5"))

    def test_expired_lease_quorum_fallback(self):
        r = read(R, primary="a", lease_valid=False, quorum=2)
        self.assertEqual((r["source"], r["value"]), ("paxos-quorum", "v7"))

    def test_quorum_must_be_majority(self):
        with self.assertRaises(ValueError):
            read(R, primary="a", lease_valid=False, quorum=1)

    def test_stale_epoch_fenced(self):
        self.assertFalse(
            write_allowed(write_epoch=3, current_epoch=4, lease_valid=True)[0]
        )

    def test_expired_lease_no_write(self):
        self.assertFalse(
            write_allowed(write_epoch=4, current_epoch=4, lease_valid=False)[0]
        )

    def test_mu_batch_atomic_across_split(self):
        m = {"u/1": "p1", "u/2": "p2"}
        r = mu_shard_batch(
            ["u/1", "u/2"], prefix="u/", p_shards=m, epoch=4, current_epoch=4
        )
        self.assertTrue(r["applied"])
        self.assertEqual(r["p_shards"], ["p1", "p2"])

    def test_mu_batch_all_or_none(self):
        r = mu_shard_batch(
            ["u/1", "x/9"],
            prefix="u/",
            p_shards={"u/1": "p1"},
            epoch=4,
            current_epoch=4,
        )
        self.assertFalse(r["applied"])
        self.assertEqual(r["keys"], [])


if __name__ == "__main__":
    unittest.main()
