import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_psa_label_lint import audit, PREFIX


def ns(name="app", **labels):
    return {"name": name, "labels": {PREFIX + k: v for k, v in labels.items()}}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(
            [], audit([ns(enforce="restricted", **{"enforce-version": "v1.30"})])
        )

    def test_missing_enforce(self):
        self.assertTrue(any("missing" in f for f in audit([ns()])))

    def test_privileged_outside_allowlist(self):
        f = audit([ns(enforce="privileged", **{"enforce-version": "v1.30"})])
        self.assertTrue(any("allowlist" in x for x in f))

    def test_privileged_system_ok(self):
        self.assertEqual(
            [],
            audit(
                [
                    ns(
                        "kube-system",
                        enforce="privileged",
                        **{"enforce-version": "v1.30"},
                    )
                ],
                system_allowlist=["kube-system"],
            ),
        )

    def test_unpinned_version(self):
        f = audit([ns(enforce="baseline")])
        self.assertTrue(any("without pinned" in x for x in f))

    def test_latest_not_pin(self):
        f = audit([ns(enforce="baseline", **{"enforce-version": "latest"})])
        self.assertTrue(any("not a pin" in x for x in f))

    def test_bad_level_and_version(self):
        f = audit([ns(enforce="yolo", **{"enforce-version": "v1.30"})])
        self.assertTrue(any("not one of" in x for x in f))
        f = audit([ns(enforce="baseline", **{"enforce-version": "1.30"})])
        self.assertTrue(any("form v1.xx" in x for x in f))

    def test_audit_without_version(self):
        f = audit(
            [
                ns(
                    enforce="restricted",
                    audit="restricted",
                    **{"enforce-version": "v1.30"},
                )
            ]
        )
        self.assertTrue(any("audit-version" in x for x in f))


if __name__ == "__main__":
    unittest.main()
