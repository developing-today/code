#!/usr/bin/env python3
"""Completion prepare/partial/recovery state machine (#9517, REL-07).

Pure model: completion is prepared against an explicit resource
allowlist and a declared policy effect set, then executed as ordered
effects (merge, verify merge, close issues, verify closure, close queue
item directly — no webhook/sweeper dependency on the normal path).
Partial effects keep a recoverable `completing` state that reports
precisely which effects landed; recovery resumes only the remaining
effects and never repeats a landed one.
"""

from __future__ import annotations

from dataclasses import dataclass, field

EFFECTS = (
    "merge_pr",
    "verify_merge",
    "close_issues",
    "verify_closure",
    "close_queue_item",
    "record_outcome",
    "release_lease",
)
STATES = ("open", "prepared", "completing", "completed", "aborted")


class CompletionError(Exception):
    pass


@dataclass
class Completion:
    item: str
    allowlist: frozenset[str]
    effects: tuple[str, ...]
    state: str = "open"
    landed: list[str] = field(default_factory=list)
    failures: dict[str, str] = field(default_factory=dict)

    def prepare(self, resources: list[str], effects: list[str]) -> None:
        if self.state != "open":
            raise CompletionError(f"cannot prepare from state {self.state}")
        outside = [r for r in resources if r not in self.allowlist]
        if outside:
            raise CompletionError(
                f"resources outside the explicit allowlist: {outside}"
            )
        unknown = [e for e in effects if e not in EFFECTS]
        if unknown:
            raise CompletionError(f"effects outside the policy effect set: {unknown}")
        if len(set(effects)) != len(effects):
            raise CompletionError("duplicate effects in the prepared plan")
        order = [EFFECTS.index(e) for e in effects]
        if order != sorted(order):
            raise CompletionError("effects must follow the canonical order")
        if "merge_pr" in effects and "verify_merge" not in effects:
            raise CompletionError("a merge without merge verification is refused")
        if "close_issues" in effects and "verify_closure" not in effects:
            raise CompletionError(
                "closing issues without closure verification is refused"
            )
        self.effects = tuple(effects)
        self.state = "prepared"

    def remaining(self) -> list[str]:
        return [e for e in self.effects if e not in self.landed]

    def execute(self, runner) -> str:
        """Run remaining effects via runner(effect) -> None or raise.

        On failure the machine stays in `completing` with the landed set
        intact; calling execute again is the recovery path and resumes
        exactly where it stopped.
        """
        if self.state not in ("prepared", "completing"):
            raise CompletionError(f"cannot execute from state {self.state}")
        self.state = "completing"
        for effect in self.remaining():
            try:
                runner(effect)
            except Exception as exc:  # partial effect: stay recoverable
                self.failures[effect] = str(exc)
                return self.state
            self.landed.append(effect)
            self.failures.pop(effect, None)
        self.state = "completed"
        return self.state

    def abort(self) -> None:
        if self.landed:
            raise CompletionError(
                "cannot abort after effects landed; recover forward instead"
            )
        self.state = "aborted"

    def report(self) -> dict:
        return {
            "item": self.item,
            "state": self.state,
            "landed": list(self.landed),
            "remaining": self.remaining(),
            "failures": dict(self.failures),
            "webhook_required": False,  # normal path never waits on a webhook
        }


def self_check() -> None:
    c = Completion("item-1", frozenset({"pr:1", "issue:2", "queue:3"}), ())
    c.prepare(
        ["pr:1", "issue:2", "queue:3"],
        [
            "merge_pr",
            "verify_merge",
            "close_issues",
            "verify_closure",
            "close_queue_item",
        ],
    )
    calls: list[str] = []

    def flaky(effect: str) -> None:
        calls.append(effect)
        if effect == "close_issues" and calls.count("close_issues") == 1:
            raise RuntimeError("closure failed")

    assert c.execute(flaky) == "completing"
    assert c.report()["landed"] == ["merge_pr", "verify_merge"]
    assert c.execute(flaky) == "completed"
    assert calls.count("merge_pr") == 1  # landed effects never repeat
    print("completion_state_machine self-check ok")


if __name__ == "__main__":
    self_check()
