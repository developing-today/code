import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_nodelocal_dnscache_check import (NodeLocalError, audit_manifest,
                                          audit_text,
                                          find_bind_addresses)

GOOD = ("bind 169.254.20.10\n"
        "forward . 10.96.0.10 {\n  force_tcp\n}\n")


class NodeLocalTests(unittest.TestCase):
    def test_good_iptables_and_ipvs(self):
        self.assertEqual(audit_text(GOOD), [])
        self.assertEqual(audit_text(GOOD, kube_proxy_mode="ipvs"), [])

    def test_ipvs_binding_clusterip_flagged(self):
        text = GOOD.replace("bind 169.254.20.10",
                            "bind 169.254.20.10 10.96.0.10")
        self.assertIn("nodelocal-ipvs-binds-coredns-clusterip",
                      audit_text(text, kube_proxy_mode="ipvs"))
        self.assertNotIn("nodelocal-ipvs-binds-coredns-clusterip",
                         audit_text(text, kube_proxy_mode="iptables"))

    def test_missing_force_tcp(self):
        self.assertIn("nodelocal-upstream-not-force-tcp",
                      audit_text(GOOD.replace("force_tcp", "prefer_tcp")))

    def test_unbracketed_ipv6_bind_and_forward(self):
        text = ("bind 169.254.20.10 fd00::10\n"
                "forward . fd00::53 {\n  force_tcp\n}\n")
        self.assertIn("nodelocal-ipv6-unbracketed", audit_text(text))

    def test_bracketed_ipv6_clean(self):
        text = ("bind 169.254.20.10 [fd00::10]\n"
                "forward . [fd00::53]:53 {\n  force_tcp\n}\n")
        self.assertEqual(audit_text(
            text, node_local_ips=("169.254.20.10", "fd00::10")), [])

    def test_no_bind_and_foreign_bind(self):
        self.assertIn("nodelocal-no-bind-address",
                      audit_text("forward . 10.96.0.10 { force_tcp }"))
        self.assertIn("nodelocal-bind-not-node-local", audit_text(
            GOOD.replace("169.254.20.10", "192.168.1.50")))

    def test_localip_flag_parsed(self):
        text = "args: -localip 169.254.20.10,10.96.0.10\n" + GOOD
        self.assertEqual(sorted(set(find_bind_addresses(text))),
                         ["10.96.0.10", "169.254.20.10"])
        self.assertIn("nodelocal-ipvs-binds-coredns-clusterip",
                      audit_text(text, kube_proxy_mode="ipvs"))

    def test_manifest_walk_and_bad_mode(self):
        manifest = {"data": {"Corefile": GOOD}}
        self.assertEqual(audit_manifest(manifest), [])
        with self.assertRaises(NodeLocalError):
            audit_text(GOOD, kube_proxy_mode="userspace")


if __name__ == "__main__":
    unittest.main()
