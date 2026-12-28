import sys, unittest, copy

sys.path.insert(0, "scripts")
import nixos_rebuild_rollback_guard as g


class T(unittest.TestCase):
    def v(self, mut):
        r = copy.deepcopy(g.GOOD)
        mut(r)
        return g.validate(r)

    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_not_retained(self):
        self.assertEqual(
            self.v(lambda r: r.update(previous_generation_retained=False)),
            ["previous-generation-not-retained"],
        )

    def test_not_armed(self):
        self.assertEqual(
            self.v(lambda r: r.update(rollback_armed=False)), ["rollback-not-armed"]
        )

    def test_probe_fail_no_rollback(self):
        self.assertEqual(
            self.v(lambda r: r["post_switch_probes"].update(tailscaled=False)),
            ["probe-failed-no-rollback"],
        )

    def test_probe_fail_rolled_back(self):
        def m(r):
            r["post_switch_probes"].update(tailscaled=False)
            r.update(
                rollback_executed=True, rollback_target="gen-41", outcome="rolled-back"
            )

        self.assertEqual(self.v(m), [])

    def test_wrong_target(self):
        def m(r):
            r["post_switch_probes"].update(tailscaled=False)
            r.update(
                rollback_executed=True, rollback_target="gen-40", outcome="rolled-back"
            )

        self.assertEqual(self.v(m), ["rollback-target-not-previous"])

    def test_unreported(self):
        def m(r):
            r["post_switch_probes"].update(tailscaled=False)
            r.update(
                rollback_executed=True,
                rollback_target="gen-41",
                outcome="rolled-back",
                failure_reported=False,
            )

        self.assertEqual(self.v(m), ["probe-failure-unreported"])

    def test_same_gen_and_probes_missing(self):
        self.assertEqual(
            self.v(lambda r: r.update(switch_generation="gen-41")),
            ["switched-to-same-generation"],
        )
        self.assertEqual(
            self.v(lambda r: r.update(post_switch_probes={})),
            ["post-switch-probes-missing"],
        )


if __name__ == "__main__":
    unittest.main()
