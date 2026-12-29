import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from otel_hostmetrics_hardening import validate_config

GOOD = {
    "receivers": {
        "hostmetrics": {"root_path": "/hostfs", "scrapers": {"cpu": {}, "memory": {}}},
        "hostmetrics/disk": {
            "root_path": "/hostfs",
            "scrapers": {"filesystem": {"exclude_fs_types": ["autofs"]}},
        },
    }
}


class HostmetricsTest(unittest.TestCase):
    def test_good_config(self):
        self.assertEqual(validate_config(GOOD, ["/hostfs", "/sys"]), [])

    def test_missing_receiver(self):
        self.assertEqual(len(validate_config({"receivers": {}}, [])), 1)

    def test_missing_root_path(self):
        cfg = {"receivers": {"hostmetrics": {"scrapers": {"cpu": {}}}}}
        self.assertEqual(len(validate_config(cfg, [])), 1)

    def test_divergent_root_path(self):
        cfg = {
            "receivers": {
                "hostmetrics": {"root_path": "/hostfs", "scrapers": {"cpu": {}}},
                "hostmetrics/disk": {
                    "root_path": "/host",
                    "scrapers": {"filesystem": {"exclude_fs_types": ["autofs"]}},
                },
            }
        }
        self.assertEqual(len(validate_config(cfg, [])), 1)

    def test_filesystem_shares_instance(self):
        cfg = {
            "receivers": {
                "hostmetrics": {
                    "root_path": "/hostfs",
                    "scrapers": {
                        "filesystem": {"exclude_fs_types": ["autofs"]},
                        "cpu": {},
                    },
                }
            }
        }
        self.assertEqual(len(validate_config(cfg, [])), 1)

    def test_autofs_not_excluded(self):
        cfg = {
            "receivers": {
                "hostmetrics/disk": {
                    "root_path": "/hostfs",
                    "scrapers": {"filesystem": {"exclude_fs_types": ["tmpfs"]}},
                }
            }
        }
        self.assertEqual(len(validate_config(cfg, [])), 1)

    def test_hwmon_without_sys(self):
        cfg = {
            "receivers": {
                "hostmetrics": {"root_path": "/hostfs", "scrapers": {"hwmon": {}}}
            }
        }
        self.assertEqual(len(validate_config(cfg, ["/hostfs"])), 1)

    def test_hwmon_with_sys_ok(self):
        cfg = {
            "receivers": {
                "hostmetrics": {"root_path": "/hostfs", "scrapers": {"hwmon": {}}}
            }
        }
        self.assertEqual(validate_config(cfg, ["/hostfs", "/sys"]), [])


if __name__ == "__main__":
    unittest.main()
