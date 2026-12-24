#!/usr/bin/env python3
"""UDP buffer-sizing + connected-socket peer-filter audit (#25384).

std::net::UdpSocket::recv_from silently truncates a datagram larger
than the receive buffer, and an unconnected point-to-point client
accepts datagrams from any sender that can reach its port. This
audit pins the contract over Rust source text: recv_from buffers
are sized for a full datagram (65507, the max UDP payload, or a
named MAX_* constant), a client socket that send_to's a fixed peer
either connect()s (kernel peer filtering) or checks the source
address of every recv_from, and set_broadcast(true) is gated
behind an explicit discovery opt-in. Pure stdlib.
"""

from __future__ import annotations

import re

MAX_UDP_PAYLOAD = 65507
_BUF = re.compile(r"\[\s*0u8\s*;\s*([0-9_]+|[A-Z][A-Z0-9_]*)\s*\]")
_RECV_FROM = re.compile(r"\.recv_from\s*\(")
_SEND_TO = re.compile(r"\.send_to\s*\(")
_CONNECT = re.compile(r"\.connect\s*\(")
_SRC_CHECK = re.compile(r"\b(src|addr|peer|source)\s*(==|!=)|\.ip\(\)\s*(==|!=)")
_BROADCAST = re.compile(r"set_broadcast\s*\(\s*true\s*\)")


def audit_source(text):
    findings = []
    if _RECV_FROM.search(text):
        sizes = [m.group(1) for m in _BUF.finditer(text)]
        numeric = [int(s.replace("_", "")) for s in sizes
                   if s[0].isdigit()]
        named = [s for s in sizes if not s[0].isdigit()]
        if not sizes:
            findings.append("recv-from-buffer-size-undeclared")
        elif numeric and max(numeric) < MAX_UDP_PAYLOAD and not named:
            findings.append(
                f"recv-from-buffer-truncates:{max(numeric)}"
                f"<{MAX_UDP_PAYLOAD}")
        if (_SEND_TO.search(text) and not _CONNECT.search(text)
                and not _SRC_CHECK.search(text)):
            findings.append("unconnected-client-accepts-any-peer")
    if _BROADCAST.search(text) and "discovery" not in text.lower():
        findings.append("broadcast-enabled-without-discovery-gate")
    return sorted(findings)


def _self_check():
    good = ("let mut buf = [0u8; 65507]; sock.connect(peer)?; "
            "sock.recv_from(&mut buf)?;")
    assert audit_source(good) == []
    bad = "let mut buf = [0u8; 512]; sock.send_to(b\"x\", peer)?; " \
          "sock.recv_from(&mut buf)?;"
    assert len(audit_source(bad)) == 2
    print("udp_socket_peer_filter_audit self-check ok")


if __name__ == "__main__":
    _self_check()
