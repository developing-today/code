#!/usr/bin/env python3
"""Regression test for push-fleet-feed.sh open_tunnel() (issue #24264).

Oracle: after a successful CONNECT (HTTP 200), the socket returned by
open_tunnel() has NO inactivity timeout (gettimeout() is None), while
the connection itself was opened with the bounded 25 s timeout. A
non-200 CONNECT reply still raises OSError and closes the socket.

The test extracts open_tunnel() from the shell script's embedded
Python (between the PYEOF heredoc markers) with ast, so it exercises
the shipped function, not a copy.
"""

import ast
import pathlib
import sys
import types

SCRIPT = pathlib.Path(__file__).with_name("push-fleet-feed.sh")


def load_open_tunnel(fake_socket_module, namespace_extra):
    src = SCRIPT.read_text()
    embedded = src.split("<<'PYEOF'\n", 1)[1].split("\nPYEOF", 1)[0]
    tree = ast.parse(embedded)
    fn = next(
        node
        for node in tree.body
        if isinstance(node, ast.FunctionDef) and node.name == "open_tunnel"
    )
    module = ast.Module(body=[fn], type_ignores=[])
    namespace = {"socket": fake_socket_module, **namespace_extra}
    exec(compile(module, "push-fleet-feed.sh:open_tunnel", "exec"), namespace)
    return namespace["open_tunnel"]


class FakeSocket:
    def __init__(self, reply):
        self._reply = reply
        self._timeout = "unset"
        self.closed = False
        self.sent = b""

    def settimeout(self, value):
        self._timeout = value

    def gettimeout(self):
        return self._timeout

    def sendall(self, data):
        self.sent += data

    def recv(self, _n):
        reply, self._reply = self._reply, b""
        return reply

    def close(self):
        self.closed = True


def make_env(reply):
    fake = FakeSocket(reply)
    calls = {}

    def create_connection(address, timeout=None):
        calls["address"] = address
        calls["timeout"] = timeout
        fake.settimeout(timeout)
        return fake

    module = types.SimpleNamespace(create_connection=create_connection)
    extra = {
        "u": types.SimpleNamespace(hostname="proxy.invalid"),
        "PROXY_PORT": 3130,
        "target_host": "100.99.113.103",
        "target_port": 22,
        "auth": "dGVzdDp0ZXN0",
    }
    return fake, calls, module, extra


def main():
    # Success path: 200 reply -> timeout cleared before relaying.
    fake, calls, module, extra = make_env(
        b"HTTP/1.1 200 Connection Established\r\n\r\n"
    )
    open_tunnel = load_open_tunnel(module, extra)
    sock, leftover = open_tunnel()
    assert calls["timeout"] == 25, f"connect timeout not bounded: {calls}"
    assert sock is fake and leftover == b""
    assert sock.gettimeout() is None, (
        f"oracle violated: relay socket keeps inactivity timeout "
        f"{sock.gettimeout()!r} after CONNECT succeeded"
    )
    assert b"Proxy-Authorization: Basic dGVzdDp0ZXN0" in fake.sent

    # Failure path: non-200 reply -> OSError, socket closed.
    fake2, _calls2, module2, extra2 = make_env(b"HTTP/1.1 403 Forbidden\r\n\r\n")
    open_tunnel2 = load_open_tunnel(module2, extra2)
    try:
        open_tunnel2()
    except OSError:
        pass
    else:
        raise AssertionError("non-200 CONNECT reply did not raise OSError")
    assert fake2.closed, "failed CONNECT socket was not closed"

    print(
        "push-fleet-feed.test.py: PASS (timeout cleared after CONNECT; "
        "bounded connect timeout kept; non-200 still fails closed)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
