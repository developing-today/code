import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_pvc_datasourceref_check import audit, check_pvc

SNAP = {
    "apiGroup": "snapshot.storage.k8s.io",
    "kind": "VolumeSnapshot",
    "name": "snap-1",
}


def pvc(name, ns, ref, **spec):
    return {
        "kind": "PersistentVolumeClaim",
        "metadata": {"name": name, "namespace": ns},
        "spec": dict(spec, dataSourceRef=ref),
    }


def grant(ns, from_ns, group, kind, name=None):
    to = {"group": group, "kind": kind}
    if name:
        to["name"] = name
    return {
        "kind": "ReferenceGrant",
        "metadata": {"name": "g", "namespace": ns},
        "spec": {
            "from": [
                {"group": "", "kind": "PersistentVolumeClaim", "namespace": from_ns}
            ],
            "to": [to],
        },
    }


class T(unittest.TestCase):
    def test_same_namespace_native_ok(self):
        self.assertEqual(audit([pvc("a", "app", SNAP)]), {})

    def test_no_ref_ok(self):
        plain = {
            "kind": "PersistentVolumeClaim",
            "metadata": {"name": "a", "namespace": "app"},
            "spec": {},
        }
        self.assertEqual(audit([plain]), {})

    def test_cross_namespace_needs_grant(self):
        self.assertTrue(audit([pvc("a", "app", dict(SNAP, namespace="backups"))]))

    def test_cross_namespace_with_grant_ok(self):
        manifests = [
            pvc("a", "app", dict(SNAP, namespace="backups")),
            grant("backups", "app", "snapshot.storage.k8s.io", "VolumeSnapshot"),
        ]
        self.assertEqual(audit(manifests), {})

    def test_grant_in_wrong_namespace(self):
        manifests = [
            pvc("a", "app", dict(SNAP, namespace="backups")),
            grant("app", "app", "snapshot.storage.k8s.io", "VolumeSnapshot"),
        ]
        self.assertTrue(audit(manifests))

    def test_grant_from_namespace_mismatch(self):
        manifests = [
            pvc("a", "app", dict(SNAP, namespace="backups")),
            grant("backups", "other", "snapshot.storage.k8s.io", "VolumeSnapshot"),
        ]
        self.assertTrue(audit(manifests))

    def test_grant_name_restriction(self):
        manifests = [
            pvc("a", "app", dict(SNAP, namespace="backups")),
            grant(
                "backups",
                "app",
                "snapshot.storage.k8s.io",
                "VolumeSnapshot",
                name="other",
            ),
        ]
        self.assertTrue(audit(manifests))
        manifests[1] = grant(
            "backups", "app", "snapshot.storage.k8s.io", "VolumeSnapshot", name="snap-1"
        )
        self.assertEqual(audit(manifests), {})

    def test_custom_populator_needs_registration(self):
        custom = {"apiGroup": "pop.example.com", "kind": "Seed", "name": "s"}
        self.assertTrue(audit([pvc("a", "app", custom)]))
        self.assertEqual(
            audit(
                [pvc("a", "app", custom)],
                registered_populators={("pop.example.com", "Seed")},
            ),
            {},
        )

    def test_datasource_and_ref_mutually_exclusive(self):
        both = pvc("a", "app", SNAP, dataSource={"kind": "VolumeSnapshot", "name": "x"})
        self.assertTrue(check_pvc(both, []))

    def test_missing_kind_or_name(self):
        self.assertTrue(check_pvc(pvc("a", "app", {"kind": "VolumeSnapshot"}), []))


if __name__ == "__main__":
    unittest.main()
