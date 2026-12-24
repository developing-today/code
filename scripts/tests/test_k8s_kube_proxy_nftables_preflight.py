import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_kube_proxy_nftables_preflight import (
    check_cluster, check_node, parse_kernel, ready)

GOOD = {"name": "node-a", "kernel_version": "6.8.0-31-generic",
        "invalid_dropped_delta": 0,
        "secondary_nic_nodeport_consumers": ["ingress"],
        "node_port_addresses": ["10.0.1.0/24"]}


class KubeProxyNftablesPreflight(unittest.TestCase):
    def rules(self, node):
        return {f["rule"] for f in check_node(node)}

    def test_good_node_ready(self):
        self.assertEqual(check_node(GOOD), [])
        self.assertTrue(ready([GOOD]))

    def test_parse_kernel(self):
        self.assertEqual(parse_kernel("5.13.0"), (5, 13))
        self.assertIsNone(parse_kernel("unknown"))

    def test_kernel_floor_inclusive(self):
        self.assertNotIn("kernel-too-old",
                         self.rules(dict(GOOD, kernel_version="5.13.0")))

    def test_old_kernel_blocked(self):
        self.assertIn("kernel-too-old",
                      self.rules(dict(GOOD, kernel_version="5.10.9")))

    def test_unparseable_kernel_blocked(self):
        self.assertIn("kernel-unparseable",
                      self.rules(dict(GOOD, kernel_version=None)))

    def test_invalid_drops_blocked(self):
        self.assertIn("conntrack-invalid-drops",
                      self.rules(dict(GOOD, invalid_dropped_delta=42)))

    def test_be_liberal_tolerates_drops(self):
        node = dict(GOOD, invalid_dropped_delta=42,
                    conntrack_tcp_be_liberal=True)
        self.assertEqual(check_node(node), [])

    def test_secondary_nic_needs_addresses(self):
        self.assertIn("nodeport-addresses-missing",
                      self.rules(dict(GOOD, node_port_addresses=[])))

    def test_wildcard_and_invalid_addresses(self):
        node = dict(GOOD, node_port_addresses=["0.0.0.0/0", "nope"])
        self.assertEqual(self.rules(node),
                         {"nodeport-address-wildcard",
                          "nodeport-address-invalid"})

    def test_empty_cluster_not_ready(self):
        self.assertFalse(ready([]))
        self.assertEqual(check_cluster([])[0]["rule"], "no-nodes")


if __name__ == "__main__":
    unittest.main()
