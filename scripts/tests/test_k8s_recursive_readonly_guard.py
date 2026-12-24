import sys, os, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from k8s_recursive_readonly_guard import audit

good = {
    "runtime": "containerd>=1.7",
    "kernel_version": [6, 8],
    "volume_mounts": [
        {
            "name": "cfg",
            "read_only": True,
            "recursive_read_only": "Enabled",
            "sealed_expected": True,
        }
    ],
}


class T(unittest.TestCase):
    def test_1(self):
        assert audit(good) == []

    def test_2(self):
        assert any(
            "readOnly" in x
            for x in audit(
                {
                    **good,
                    "volume_mounts": [{"name": "c", "recursive_read_only": "Enabled"}],
                }
            )
        )

    def test_3(self):
        assert any(
            "subPath" in x
            for x in audit(
                {
                    **good,
                    "volume_mounts": [
                        {
                            "name": "c",
                            "read_only": True,
                            "recursive_read_only": "Enabled",
                            "sub_path": "x",
                        }
                    ],
                }
            )
        )

    def test_4(self):
        assert any(
            "Bidirectional" in x
            for x in audit(
                {
                    **good,
                    "volume_mounts": [
                        {
                            "name": "c",
                            "read_only": True,
                            "recursive_read_only": "Enabled",
                            "mount_propagation": "Bidirectional",
                        }
                    ],
                }
            )
        )

    def test_5(self):
        assert any(
            "sealed" in x
            for x in audit(
                {
                    **good,
                    "volume_mounts": [
                        {"name": "c", "read_only": True, "sealed_expected": True}
                    ],
                }
            )
        )

    def test_6(self):
        assert any(
            "runtime support" in x
            for x in audit({"volume_mounts": good["volume_mounts"]})
        )

    def test_7(self):
        assert any("kernel" in x for x in audit({**good, "kernel_version": [5, 4]}))

    def test_8(self):
        assert any(
            "not Enabled" in x
            for x in audit(
                {
                    **good,
                    "volume_mounts": [
                        {"name": "c", "recursive_read_only": "Sometimes"}
                    ],
                }
            )
        )


if __name__ == "__main__":
    unittest.main()
