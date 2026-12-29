#!/usr/bin/env python3
"""HTTP/2 connection-window accounting and reset-abuse budget core (#24735).

Models the two ingress invariants from CVE-2023-44487 / CVE-2025-55163:
every DATA frame is charged against the connection-level flow-control
window (not only its stream window), and both client-sent and
server-emitted RST_STREAM frames count toward one per-connection reset
budget; exceeding it terminates the connection.
"""

from dataclasses import dataclass, field

INITIAL_WINDOW = 65535
MAX_WINDOW = 2**31 - 1


class FlowControlError(Exception):
    pass


@dataclass
class ConnectionBudget:
    reset_budget: int = 100
    conn_window: int = INITIAL_WINDOW
    stream_windows: dict = field(default_factory=dict)
    resets_client: int = 0
    resets_server: int = 0
    terminated: bool = False

    def open_stream(self, sid):
        if self.terminated:
            raise FlowControlError("connection terminated")
        self.stream_windows.setdefault(sid, INITIAL_WINDOW)

    def charge_data(self, sid, nbytes, padding=0):
        """Charge DATA (payload + padding) to stream AND connection windows."""
        if self.terminated:
            raise FlowControlError("connection terminated")
        if nbytes < 0 or padding < 0:
            raise FlowControlError("negative DATA length")
        total = nbytes + padding
        if sid not in self.stream_windows:
            raise FlowControlError(f"DATA on unknown stream {sid}")
        if total > self.stream_windows[sid]:
            raise FlowControlError("stream window exceeded")
        if total > self.conn_window:
            raise FlowControlError("connection window exceeded")
        self.stream_windows[sid] -= total
        self.conn_window -= total
        return self.conn_window

    def window_update(self, sid, increment):
        """sid 0 = connection window; increments must be 1..2^31-1, no overflow."""
        if not 1 <= increment <= MAX_WINDOW:
            raise FlowControlError("invalid WINDOW_UPDATE increment")
        if sid == 0:
            if self.conn_window + increment > MAX_WINDOW:
                raise FlowControlError("connection window overflow")
            self.conn_window += increment
        else:
            if sid not in self.stream_windows:
                raise FlowControlError(f"WINDOW_UPDATE on unknown stream {sid}")
            if self.stream_windows[sid] + increment > MAX_WINDOW:
                raise FlowControlError("stream window overflow")
            self.stream_windows[sid] += increment

    def record_reset(self, origin):
        """Both origins count; exceeding the budget terminates the connection."""
        if origin == "client":
            self.resets_client += 1
        elif origin == "server":
            self.resets_server += 1
        else:
            raise FlowControlError(f"unknown reset origin {origin!r}")
        if self.resets_client + self.resets_server > self.reset_budget:
            self.terminated = True
        return self.terminated


def audit(events, reset_budget=100):
    """Replay ('data', sid, n[, pad]) / ('reset', origin) / ('wu', sid, inc).

    Returns findings; a connection that should have terminated but kept
    accepting events is itself a finding.
    """
    conn = ConnectionBudget(reset_budget=reset_budget)
    findings = []
    for ev in events:
        if conn.terminated:
            findings.append("event-after-termination")
            break
        try:
            if ev[0] == "open":
                conn.open_stream(ev[1])
            elif ev[0] == "data":
                conn.charge_data(ev[1], ev[2], ev[3] if len(ev) > 3 else 0)
            elif ev[0] == "wu":
                conn.window_update(ev[1], ev[2])
            elif ev[0] == "reset":
                if conn.record_reset(ev[1]):
                    findings.append("reset-budget-exceeded:terminate")
            else:
                findings.append(f"unknown-event:{ev[0]}")
        except FlowControlError as exc:
            findings.append(f"flow-control:{exc}")
    return findings


def _self_check():
    c = ConnectionBudget(reset_budget=2)
    c.open_stream(1)
    c.charge_data(1, 100, padding=10)
    assert c.conn_window == INITIAL_WINDOW - 110
    assert c.record_reset("server") is False
    assert c.record_reset("client") is False
    assert c.record_reset("server") is True
    print("h2_window_reset_budget self-check ok")


if __name__ == "__main__":
    _self_check()
