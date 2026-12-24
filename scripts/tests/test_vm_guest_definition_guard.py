import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from vm_guest_definition_guard import check

good = {
    "guest_class": "microvm",
    "generation": {
        "domain_definition": "prometheus",
        "disk_image": "flake-built",
        "source_rev": "abc123",
    },
    "rollback_from_flake_state": True,
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check(good), [])

    def test_bad_class(self):
        g = dict(good, guest_class="docker")
        self.assertTrue(check(g))

    def test_libvirt_no_pick(self):
        g = dict(good, guest_class="libvirt")
        self.assertTrue(check(g))

    def test_missing_rev(self):
        g = dict(good, generation={"domain_definition": "x", "disk_image": "y"})
        self.assertTrue(check(g))

    def test_data_inside(self):
        g = dict(good, data_volume_inside_generation=True)
        self.assertTrue(check(g))

    def test_drift_no_waiver(self):
        g = dict(good, os_definition_drift=True)
        self.assertTrue(check(g))

    def test_waiver_incomplete(self):
        g = dict(good, os_definition_drift=True, waiver={"owner": "drew"})
        self.assertTrue(check(g))

    def test_no_rollback(self):
        g = dict(good, rollback_from_flake_state=False)
        self.assertTrue(check(g))


if __name__ == "__main__":
    unittest.main()
