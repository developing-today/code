#!/usr/bin/env python3
"""Group-commit batching for the durable-append ceiling (#22122).

Journal append plus fsync measures ~5,180 us median, capping an
unbatched world at ~193 appends/sec against 2,000/sec demand.
Group commit coalesces appends arriving inside a bounded window
(or up to a bounded batch size) behind one fsync; no append is
acknowledged before its batch's fsync completes, a failed fsync
fails the whole batch (never a silent partial ack), and the window
bounds added latency. Pure scheduling core; journal wiring remains
on #22122 / #8239.
"""

import sys

DEFAULT_WINDOW_US = 2000
DEFAULT_MAX_BATCH = 64
FSYNC_US = 5180


class GroupCommitBatcher:
    def __init__(self, window_us=DEFAULT_WINDOW_US, max_batch=DEFAULT_MAX_BATCH):
        if window_us <= 0 or max_batch <= 0:
            raise ValueError("window and max_batch must be positive")
        self.window_us = window_us
        self.max_batch = max_batch
        self._pending = []
        self._opened_at = None
        self.batches = 0
        self.fsyncs = 0

    def submit(self, item, now_us):
        """Queue an append; returns a ready batch to fsync, or None."""
        if self._opened_at is not None and now_us < self._opened_at:
            raise ValueError("time moved backwards")
        if not self._pending:
            self._opened_at = now_us
        self._pending.append(item)
        if (
            len(self._pending) >= self.max_batch
            or now_us - self._opened_at >= self.window_us
        ):
            return self._flush()
        return None

    def poll(self, now_us):
        """Flush if the window has elapsed with items pending."""
        if self._pending and now_us - self._opened_at >= self.window_us:
            return self._flush()
        return None

    def _flush(self):
        batch, self._pending = self._pending, []
        self._opened_at = None
        self.batches += 1
        return batch

    def commit(self, batch, fsync_ok):
        """Acknowledge a flushed batch only on fsync success."""
        self.fsyncs += 1
        if not fsync_ok:
            return False, "fsync failed; batch not acknowledged"
        return True, "committed %d" % len(batch)

    def ceiling_per_sec(self):
        """Sustained appends/sec if every batch fills: one fsync per
        max_batch appends."""
        return self.max_batch * 1_000_000 // FSYNC_US


def _self_check():
    b = GroupCommitBatcher(window_us=100, max_batch=3)
    assert b.submit("a", 0) is None
    assert b.submit("b", 10) is None
    assert b.submit("c", 20) == ["a", "b", "c"]
    assert b.ceiling_per_sec() > 193
    print("group_commit_batcher self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
