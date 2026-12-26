import sys, unittest

sys.path.insert(0, "scripts")
from fleet_binary_self_release_guard import (
    FleetRelease,
    is_newer,
    parse_version,
    validate,
)


def base(**kw):
    d = dict(name="fleet")
    d.update(kw)
    return FleetRelease(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_legacy_static_tag(self):
        findings = validate([base(tag="fleet-static-abc1234")])
        self.assertTrue(any("legacy" in x for x in findings))
        self.assertTrue(any("not fleet/vX.Y.Z" in x for x in findings))

    def test_repo_version_mismatch(self):
        self.assertTrue(
            any("repo version" in x for x in validate([base(repo_version="1.2.4")]))
        )

    def test_version_must_advance(self):
        self.assertTrue(
            any(
                "does not advance" in x
                for x in validate([base(tag="fleet/v1.2.2", repo_version="1.2.2")])
            )
        )

    def test_sha256_shape(self):
        self.assertTrue(
            any("sha256" in x for x in validate([base(artifact_sha256="xyz")]))
        )

    def test_bootstrap_latest_and_verifies(self):
        findings = validate(
            [base(bootstrap_pin="fleet/v1.2.2", bootstrap_verifies_sha256=False)]
        )
        self.assertTrue(any("not latest" in x for x in findings))
        self.assertTrue(any("does not verify" in x for x in findings))

    def test_single_publish_path(self):
        findings = validate(
            [base(publish_path="publish-fleet.sh", publish_fleet_sh_retired=False)]
        )
        self.assertTrue(any("fleet release" in x for x in findings))
        self.assertTrue(any("dual publish" in x for x in findings))

    def test_version_helpers(self):
        self.assertEqual(parse_version("fleet/v2.0.10"), (2, 0, 10))
        self.assertIsNone(parse_version("v2.0.10"))
        self.assertTrue(is_newer("fleet/v1.2.10", "fleet/v1.2.9"))
        self.assertFalse(is_newer("fleet/v1.2.3", "fleet/v1.2.3"))


if __name__ == "__main__":
    unittest.main()
