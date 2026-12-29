#!/usr/bin/env python3
"""Checkpoint and handoff snapshot interoperability (#9465, JRN-03).

Pure model: a journal checkpoint reference carries objective,
done/remaining, paths, branch/commit, test state, blocker edges,
hydration/cursor refs, and the next action — everything a successor
session needs to resume without re-deriving state. A handoff never
implies completion: the snapshot has no completed state, and a snapshot
claiming done work must still name a next action or an explicit
blocker. Snapshots round-trip through JSON unchanged (interoperability
between seats/tools), and unknown fields are refused rather than
silently dropped.
"""

from __future__ import annotations

import json
from dataclasses import asdict, dataclass, field

TEST_STATES = ("not_run", "running", "passed", "failed", "partial")
FIELDS = (
    "objective",
    "done",
    "remaining",
    "paths",
    "branch",
    "commit",
    "test_state",
    "blocker_edges",
    "hydration_refs",
    "cursor",
    "next_action",
    "author",
    "created_at",
)


class SnapshotError(Exception):
    pass


@dataclass
class Checkpoint:
    objective: str
    done: list[str]
    remaining: list[str]
    paths: list[str]
    branch: str
    commit: str
    test_state: str
    blocker_edges: list[str]
    hydration_refs: list[str]
    cursor: str
    next_action: str
    author: str
    created_at: str
    schema: int = 1

    def validate(self) -> None:
        if self.schema != 1:
            raise SnapshotError(f"unsupported snapshot schema {self.schema}")
        if not self.objective.strip():
            raise SnapshotError("a checkpoint without an objective is refused")
        if self.test_state not in TEST_STATES:
            raise SnapshotError(f"unknown test_state {self.test_state!r}")
        if not self.commit.strip():
            raise SnapshotError("branch/commit anchor is required")
        overlap = set(self.done) & set(self.remaining)
        if overlap:
            raise SnapshotError(f"items both done and remaining: {sorted(overlap)}")
        # A handoff never implies completion: there is always either a
        # next action for the successor or a named blocker stopping it.
        if not self.next_action.strip() and not self.blocker_edges:
            raise SnapshotError(
                "handoff must name a next action or a blocker; "
                "silence would imply completion"
            )

    def to_json(self) -> str:
        self.validate()
        return json.dumps(asdict(self), sort_keys=True)

    @classmethod
    def from_json(cls, text: str) -> "Checkpoint":
        try:
            data = json.loads(text)
        except json.JSONDecodeError as exc:
            raise SnapshotError(f"snapshot is not JSON: {exc}") from exc
        if not isinstance(data, dict):
            raise SnapshotError("snapshot must be a JSON object")
        unknown = set(data) - set(FIELDS) - {"schema"}
        if unknown:
            raise SnapshotError(
                f"unknown snapshot fields refused, not dropped: {sorted(unknown)}"
            )
        missing = [f for f in FIELDS if f not in data]
        if missing:
            raise SnapshotError(f"snapshot missing required fields: {missing}")
        snap = cls(**data)
        snap.validate()
        return snap

    def resume_brief(self) -> str:
        self.validate()
        lines = [
            f"Objective: {self.objective}",
            f"Anchor: {self.branch}@{self.commit} (tests: {self.test_state})",
            f"Done: {len(self.done)}; remaining: {len(self.remaining)}",
        ]
        if self.blocker_edges:
            lines.append(f"Blocked by: {', '.join(self.blocker_edges)}")
        if self.next_action.strip():
            lines.append(f"Next: {self.next_action}")
        return "\n".join(lines)


def self_check() -> None:
    snap = Checkpoint(
        objective="land the slice",
        done=["claim"],
        remaining=["merge"],
        paths=["scripts/x.py"],
        branch="lane-im",
        commit="abc123",
        test_state="passed",
        blocker_edges=[],
        hydration_refs=["issue:9465"],
        cursor="comments:8042962618",
        next_action="open the PR",
        author="felix",
        created_at="2026-12-24T18:45:00Z",
    )
    assert Checkpoint.from_json(snap.to_json()) == snap
    bad = Checkpoint(**{**asdict(snap), "next_action": "", "blocker_edges": []})
    try:
        bad.validate()
        raise AssertionError("silent handoff must be refused")
    except SnapshotError:
        pass
    print("checkpoint_handoff_snapshot self-check ok")


if __name__ == "__main__":
    self_check()
