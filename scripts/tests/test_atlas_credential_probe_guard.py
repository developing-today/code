import sys, unittest, copy

sys.path.insert(0, "scripts")
import atlas_credential_probe_guard as g


class T(unittest.TestCase):
    def v(self, mut):
        r = copy.deepcopy(g.GOOD)
        mut(r)
        return g.validate(r)

    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_count(self):
        self.assertEqual(
            self.v(lambda r: r["surfaces"].pop()), ["surface-count-not-four"]
        )

    def test_credential_missing(self):
        self.assertEqual(
            self.v(lambda r: r["surfaces"][0].update(credential_configured=False)),
            ["credential-missing-mcpx"],
        )

    def test_probe_failed(self):
        self.assertEqual(
            self.v(lambda r: r["surfaces"][1].update(probe_ok=False)),
            ["probe-failed-opencode"],
        )

    def test_negative_accepted(self):
        self.assertEqual(
            self.v(lambda r: r["surfaces"][2].update(negative_probe_rejected=False)),
            ["negative-probe-accepted-openchamber"],
        )

    def test_shared_credential(self):
        self.assertEqual(
            self.v(lambda r: r["surfaces"][3].update(credential_id="cred-1")),
            ["shared-credential-id"],
        )

    def test_duplicate_surface(self):
        self.assertEqual(
            self.v(lambda r: r["surfaces"][3].update(name="mcpx")),
            ["duplicate-surface-mcpx"],
        )

    def test_surfaces_missing(self):
        self.assertEqual(
            self.v(lambda r: r.pop("surfaces")),
            ["surfaces-missing", "surface-count-not-four"],
        )


if __name__ == "__main__":
    unittest.main()
