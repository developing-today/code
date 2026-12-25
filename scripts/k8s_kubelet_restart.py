#!/usr/bin/env python3
"""Kubelet restart readiness preservation (KEP-4781, #29445).

A kubelet restart/upgrade is not a container restart: Started/Ready
probe state must be preserved so pods do not flap NotReady (and drop
out of Service endpoints) merely because kubelet restarted. A real
container exit is different -- readiness may legitimately drop then.
"""

from __future__ import annotations

import sys
from dataclasses import dataclass


@dataclass(frozen=True)
class ContainerStatus:
    name: str
    started: bool
    ready: bool
    restart_count: int
    running: bool = True


def assess_restart(before, after, kubelet_restart_only: bool = True) -> list[str]:
    """Return violations of readiness-preservation across a restart."""
    errors: list[str] = []
    after_by_name = {c.name: c for c in after}
    for b in before:
        a = after_by_name.get(b.name)
        if a is None:
            errors.append(f"{b.name}: container vanished across restart")
            continue
        if kubelet_restart_only and a.restart_count != b.restart_count:
            errors.append(
                f"{b.name}: restartCount changed {b.restart_count} -> "
                f"{a.restart_count} on kubelet restart alone"
            )
        if not a.running:
            continue  # real exit: readiness drop is legitimate
        if b.started and not a.started:
            errors.append(f"{b.name}: Started probe state lost (True -> False)")
        if b.ready and not a.ready:
            errors.append(
                f"{b.name}: Ready flapped True -> False across kubelet "
                "restart; pod would leave Service endpoints"
            )
        if a.ready and not a.started:
            errors.append(f"{b.name}: Ready=True while Started=False")
    for a in after:
        if a.name not in {b.name for b in before} and kubelet_restart_only:
            errors.append(f"{a.name}: new container appeared on kubelet restart")
    return errors


def pod_ready(statuses) -> bool:
    """Pod Ready iff every container is Ready (and at least one exists)."""
    return bool(statuses) and all(c.ready for c in statuses)


def endpoints_would_flap(before, after) -> bool:
    return pod_ready(before) and not pod_ready(after)


def _self_check() -> None:
    before = [ContainerStatus("app", True, True, 2)]
    preserved = [ContainerStatus("app", True, True, 2)]
    flapped = [ContainerStatus("app", False, False, 2)]
    assert assess_restart(before, preserved) == []
    assert assess_restart(before, flapped) != []
    assert endpoints_would_flap(before, flapped)
    assert not endpoints_would_flap(before, preserved)
    print("k8s_kubelet_restart: ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
