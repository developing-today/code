import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from udp_socket_peer_filter_audit import audit_source


class T(unittest.TestCase):
    def test_connected_full_buffer(self):
        src = (
            "let mut buf = [0u8; 65507]; sock.connect(peer)?; "
            "sock.recv_from(&mut buf)?;"
        )
        self.assertEqual(audit_source(src), [])

    def test_named_max_constant(self):
        src = "let mut buf = [0u8; MAX_DATAGRAM]; sock.recv_from(&mut buf)?;"
        self.assertEqual(audit_source(src), [])

    def test_small_buffer_truncates(self):
        src = "let mut buf = [0u8; 512]; sock.recv_from(&mut buf)?;"
        self.assertTrue(any("truncates" in x for x in audit_source(src)))

    def test_undeclared_buffer(self):
        src = "sock.recv_from(&mut buf)?;"
        self.assertIn("recv-from-buffer-size-undeclared", audit_source(src))

    def test_unconnected_client(self):
        src = (
            "let mut buf = [0u8; 65507]; sock.send_to(b, peer)?; "
            "sock.recv_from(&mut buf)?;"
        )
        self.assertIn("unconnected-client-accepts-any-peer", audit_source(src))

    def test_source_check_ok(self):
        src = (
            "let mut buf = [0u8; 65507]; sock.send_to(b, peer)?; "
            "let (_, src) = sock.recv_from(&mut buf)?; "
            "if src != peer { return; }"
        )
        self.assertEqual(audit_source(src), [])

    def test_broadcast_ungated(self):
        self.assertIn(
            "broadcast-enabled-without-discovery-gate",
            audit_source("sock.set_broadcast(true)?;"),
        )

    def test_broadcast_discovery_gated(self):
        src = "// discovery opt-in\nsock.set_broadcast(true)?;"
        self.assertEqual(audit_source(src), [])


if __name__ == "__main__":
    unittest.main()
