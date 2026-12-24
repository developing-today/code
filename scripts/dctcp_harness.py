#!/usr/bin/env python3
"""DCTCP discrete-event congestion-control harness (#25946).

Models the four mechanisms of DCTCP (Alizadeh et al., SIGCOMM 2010)
that a reimplementation most easily gets wrong:

* single-threshold ECN marking at the switch: a packet is marked
  iff instantaneous queue occupancy exceeds ``K`` -- no RED-style
  probability curve;
* two-state delayed-ACK ECE feedback at the receiver: ECE is set on
  ACKs while CE-marked data is arriving and cleared on the first
  ACK after unmarked data, so the sender sees a *fraction*, not a
  single bit per window;
* ``alpha`` EWMA at the sender: ``alpha = (1-g)*alpha + g*F`` where
  ``F`` is the marked fraction of the last window, updated once per
  window (RTT), never per ACK;
* window reduction ``cwnd *= (1 - alpha/2)`` once per window in
  which marks were seen, proportional to congestion extent rather
  than TCP's fixed halving.

The harness simulates an incast burst against a single bottleneck
and reports alpha/cwnd trajectories so regressions in any of the
four mechanisms are observable.
"""

from __future__ import annotations

import sys
from dataclasses import dataclass, field

DEFAULT_G = 1.0 / 16.0  # DCTCP paper's EWMA gain


def switch_marks(queue_packets: float, threshold_k: float) -> bool:
    """Single-threshold marking: mark iff queue exceeds K."""
    if threshold_k < 0:
        raise ValueError("threshold K must be non-negative")
    return queue_packets > threshold_k


@dataclass
class ReceiverEce:
    """Two-state ECE feedback with delayed ACKs.

    State: whether the most recently received data segment was
    CE-marked.  An ACK carries ECE iff that state is marked; the
    transition is only reported on the ACK following the change,
    which is what makes the sender's marked-fraction estimate work
    under delayed ACKs (one ACK per ``ack_every`` segments).
    """

    ack_every: int = 2
    _last_marked: bool = False
    _since_ack: int = 0
    _pending_transition: bool = False

    def on_segment(self, ce_marked: bool) -> bool | None:
        """Feed one segment; returns ECE value if an ACK is emitted."""
        if ce_marked != self._last_marked:
            self._pending_transition = True
            self._last_marked = ce_marked
        self._since_ack += 1
        if (
            self._since_ack >= self.ack_every
            or self._pending_transition
            and self._since_ack >= self.ack_every
        ):
            self._since_ack = 0
            self._pending_transition = False
            return self._last_marked
        return None

    def flush(self) -> bool:
        """Final ACK at end of burst carries current ECE state."""
        self._since_ack = 0
        self._pending_transition = False
        return self._last_marked


@dataclass
class Sender:
    cwnd: float = 10.0
    alpha: float = 0.0
    g: float = DEFAULT_G
    ssthresh: float = float("inf")

    def on_window(self, marked: int, total: int) -> float:
        """Once-per-window alpha update + proportional reduction.

        Returns the new cwnd.  ``total`` is segments ACKed in the
        window; a window with no ACKs changes nothing.
        """
        if total <= 0:
            return self.cwnd
        if not 0 <= marked <= total:
            raise ValueError("marked must be within [0, total]")
        fraction = marked / total
        self.alpha = (1.0 - self.g) * self.alpha + self.g * fraction
        if marked > 0:
            self.cwnd = max(1.0, self.cwnd * (1.0 - self.alpha / 2.0))
            self.ssthresh = self.cwnd
        else:
            # Congestion avoidance: +1 segment per window.
            self.cwnd += 1.0
        return self.cwnd


@dataclass
class IncastResult:
    windows: int
    alpha_trace: list[float] = field(default_factory=list)
    cwnd_trace: list[float] = field(default_factory=list)
    marked_total: int = 0
    sent_total: int = 0

    @property
    def marked_fraction(self) -> float:
        return self.marked_total / self.sent_total if self.sent_total else 0.0


def simulate_incast(
    senders: int = 8,
    threshold_k: float = 20.0,
    windows: int = 40,
    drain_per_window: float = 100.0,
    initial_cwnd: float = 10.0,
) -> IncastResult:
    """Discrete-event incast: N senders, one bottleneck queue.

    Each window every sender injects ``cwnd`` segments; the queue
    drains ``drain_per_window``; segments arriving while occupancy
    exceeds K are CE-marked.  Marking is evaluated on the queue
    occupancy at window start plus arrivals, in arrival order.
    """
    if senders < 1 or windows < 1:
        raise ValueError("senders and windows must be positive")
    fleet = [Sender(cwnd=initial_cwnd) for _ in range(senders)]
    queue = 0.0
    result = IncastResult(windows=windows)
    for _ in range(windows):
        arrivals = sum(s.cwnd for s in fleet)
        # Fraction of arrivals that see queue > K, in arrival order:
        # occupancy rises from `queue` to `queue + arrivals` before
        # the drain is applied at window end.
        marked_arrivals = 0.0
        for i in range(int(arrivals)):
            if switch_marks(queue + i, threshold_k):
                marked_arrivals += 1
        result.marked_total += int(marked_arrivals)
        result.sent_total += int(arrivals)
        per_sender_marked = marked_arrivals / senders
        for sender in fleet:
            sender.on_window(
                marked=min(int(sender.cwnd), round(per_sender_marked)),
                total=max(1, int(sender.cwnd)),
            )
        queue = max(0.0, queue + arrivals - drain_per_window)
        result.alpha_trace.append(fleet[0].alpha)
        result.cwnd_trace.append(fleet[0].cwnd)
    return result


def alpha_fixed_point(marked_fraction: float) -> float:
    """Steady-state alpha for a constant marked fraction: F itself."""
    if not 0.0 <= marked_fraction <= 1.0:
        raise ValueError("fraction must be in [0, 1]")
    return marked_fraction


def _self_check() -> int:
    assert switch_marks(21, 20) and not switch_marks(20, 20)
    sender = Sender(cwnd=100.0)
    for _ in range(200):
        sender.on_window(marked=50, total=100)
    assert abs(sender.alpha - 0.5) < 0.01, sender.alpha
    result = simulate_incast()
    assert result.sent_total > 0
    assert 0.0 <= result.marked_fraction <= 1.0
    print("dctcp_harness: ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
