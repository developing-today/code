#!/usr/bin/env python3
"""Dense-slot export + replay checkpoint policy (#24344).

Pure core comparing collect-and-sort export with an indexed dense
destination buffer under one sorted-map oracle: duplicate slots,
missing live rows and retired generations are refused, scratch
allocation is accounted, and a full checkpoint plus action tail
restores at an off-boundary tick rejecting gaps while a repeated
or interrupted action cannot cause a duplicate generation.
"""

from __future__ import annotations

ROW_BYTES = 40
CADENCES = (1, 8, 32)


class ExportError(ValueError):
    pass


def _validate(rows, live):
    seen_slots, seen_ids = set(), set()
    for r in rows:
        if r["slot"] in seen_slots:
            raise ExportError(f"duplicate slot {r['slot']}")
        if r["id"] in seen_ids:
            raise ExportError(f"duplicate id {r['id']}")
        if live.get(r["id"]) != r["generation"]:
            raise ExportError(f"retired/missing generation for {r['id']}")
        seen_slots.add(r["slot"])
        seen_ids.add(r["id"])
    missing = set(live) - seen_ids
    if missing:
        raise ExportError(f"missing live rows {sorted(missing)}")


def sorted_export(rows, live):
    _validate(rows, live)
    return [dict(r) for r in sorted(rows, key=lambda r: r["id"])]


def dense_export(rows, live, capacity, reuse_scratch=False):
    """Rows placed at their slot; returns (buffer, accounting)."""
    _validate(rows, live)
    if capacity < len(rows):
        raise ExportError("dense buffer smaller than live set")
    for r in rows:
        if not 0 <= r["slot"] < capacity:
            raise ExportError(f"slot {r['slot']} outside capacity")
    buf = [None] * capacity
    for r in rows:
        buf[r["slot"]] = dict(r)
    scratch = 0 if reuse_scratch else capacity * ROW_BYTES
    return buf, {
        "scratch_bytes": scratch,
        "capacity": capacity,
        "live": len(rows),
        "wasted_slots": capacity - len(rows),
    }


def exports_agree(rows, live, capacity):
    buf, _ = dense_export(rows, live, capacity)
    dense = sorted((r for r in buf if r), key=lambda r: r["id"])
    return dense == sorted_export(rows, live)


def cadence_plan(cadence, tick_ms):
    if cadence not in CADENCES:
        raise ExportError(f"cadence must be one of {CADENCES}")
    if tick_ms <= 0:
        raise ExportError("tick_ms must be positive")
    return {"cadence": cadence, "worst_stale_ms": (cadence - 1) * tick_ms}


class Replay:
    """Checkpoint + action tail; gaps rejected, repeats idempotent."""

    def __init__(self, checkpoint_tick, rows, live):
        _validate(rows, live)
        self.tick = checkpoint_tick
        self.rows = {r["id"]: dict(r) for r in rows}
        self.live = dict(live)
        self.next_seq = 1
        self.applied = set()

    def apply(self, seq, action):
        if seq in self.applied:
            return False  # repeated/interrupted: no duplicate effect
        if seq != self.next_seq:
            raise ExportError(f"tail gap: want {self.next_seq} got {seq}")
        kind = action["kind"]
        if kind == "replace":
            old = action["id"]
            if old not in self.live:
                raise ExportError("replace of non-live id")
            gen = self.live[old] + 1
            if action.get("generation", gen) != gen:
                raise ExportError("replacement generation must advance by 1")
            try:
                replacement = {
                    **self.rows[old],
                    "generation": gen,
                    "x": action["x"],
                    "y": action["y"],
                }
            except KeyError as exc:
                raise ExportError(f"replacement missing field {exc.args[0]!r}") from exc
            self.live[old] = gen
            self.rows[old] = replacement
        elif kind == "move":
            if action["id"] not in self.live:
                raise ExportError("move of non-live id")
            self.rows[action["id"]].update(x=action["x"], y=action["y"])
        else:
            raise ExportError(f"unknown action {kind!r}")
        self.applied.add(seq)
        self.next_seq += 1
        self.tick = action.get("tick", self.tick)
        return True

    def snapshot(self):
        return sorted_export(list(self.rows.values()), self.live)


def keep_existing_path(sorted_range, dense_range, replay_bounded=True):
    """Keep collect-and-sort if ranges overlap or replay unbounded."""
    if not replay_bounded:
        return True
    return not (dense_range[1] < sorted_range[0] or sorted_range[1] < dense_range[0])


def _self_check():
    rows = [{"id": "a", "slot": 0, "generation": 1, "x": 1, "y": 2}]
    assert exports_agree(rows, {"a": 1}, 4)
    print("dense_slot_export self-check ok")


if __name__ == "__main__":
    _self_check()
