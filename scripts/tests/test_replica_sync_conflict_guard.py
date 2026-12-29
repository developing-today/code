import sys, unittest

sys.path.insert(0, "scripts")
import replica_sync_conflict_guard as g


class T(unittest.TestCase):
    def v(self, **k):
        return g.validate({**g.GOOD, **k})

    def test_good(self):
        self.assertEqual(self.v(), [])

    def test_seq(self):
        self.assertEqual(self.v(seq=41), ["seq-not-monotonic"])

    def test_dropped(self):
        self.assertEqual(self.v(write_dropped=True), ["write-silently-dropped"])

    def test_conflict(self):
        self.assertEqual(
            self.v(conflict=True, conflict_surfaced=False), ["conflict-unsurfaced"]
        )

    def test_replay(self):
        self.assertEqual(self.v(replay_idempotent=False), ["replay-not-idempotent"])

    def test_diverged(self):
        self.assertEqual(
            self.v(diverged=True, broker_authoritative=False),
            ["divergence-not-broker-authoritative"],
        )

    def test_stale(self):
        self.assertEqual(
            self.v(stale_read=True, stale_labelled=False), ["stale-read-unlabelled"]
        )

    def test_broker_down(self):
        self.assertEqual(
            self.v(broker_down=True, queued_locally=False),
            ["broker-down-write-not-queued"],
        )


if __name__ == "__main__":
    unittest.main()
