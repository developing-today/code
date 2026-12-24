#!/usr/bin/env python3
"""OTel k8seventsreceiver deployment validation (#27322).

The k8sevents receiver watches Kubernetes Events; two active
receivers emit every event twice.  A deployment is therefore
only sound when exactly one receiver is active: either a single
replica (with a strategy that never surges a second pod), or
several replicas behind leader election (the k8s lease
extension).  Restart/failover deduplication needs checkpoint
storage the successor can read -- a ReadWriteMany volume when
more than one pod may take over -- and ``dedup_interval`` must
be bounded: too short floods duplicates, too long holds
unbounded dedup state and delays legitimate repeats.
"""

import re

_DURATION = re.compile(r"^([0-9]+(?:\.[0-9]+)?)(ms|s|m|h)$")
_UNITS = {"ms": 0.001, "s": 1, "m": 60, "h": 3600}
MIN_DEDUP_SECONDS = 60
MAX_DEDUP_SECONDS = 24 * 3600


def parse_duration(value):
    """Parse a Go-style duration ('30s', '10m', '1h') to seconds."""
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value)
    match = _DURATION.match(str(value).strip())
    if not match:
        raise ValueError(f"unparsable duration: {value!r}")
    return float(match.group(1)) * _UNITS[match.group(2)]


def validate_deployment(config):
    """Return (errors, warnings).

    Config: {replicas, strategy {type, max_surge}, leader_election
    (bool), checkpoint {storage: bool, access_modes: [...]},
    receiver {dedup_interval}, rbac {resources, verbs}}.
    """
    errors, warnings = [], []
    config = dict(config or {})
    replicas = int(config.get("replicas", 1))
    leader_election = bool(config.get("leader_election"))
    strategy = dict(config.get("strategy") or {})
    if replicas < 1:
        errors.append("replicas must be at least 1")
    if replicas > 1 and not leader_election:
        errors.append(
            f"{replicas} replicas without leader election: every "
            "Kubernetes event would be emitted once per replica"
        )
    surge = strategy.get("max_surge")
    if (
        replicas == 1
        and not leader_election
        and strategy.get("type", "RollingUpdate") == "RollingUpdate"
        and str(surge) not in ("0", "0%")
    ):
        errors.append(
            "single-replica RollingUpdate with max_surge unset/positive "
            "briefly runs two receivers; use Recreate or max_surge 0"
        )

    checkpoint = dict(config.get("checkpoint") or {})
    if not checkpoint.get("storage"):
        warnings.append(
            "no checkpoint storage: restart/failover replays events "
            "inside the dedup window as duplicates"
        )
    elif replicas > 1 or leader_election:
        modes = set(checkpoint.get("access_modes") or [])
        if "ReadWriteMany" not in modes:
            errors.append(
                "checkpoint volume must be ReadWriteMany so a successor "
                f"pod can take over, got access_modes {sorted(modes)}"
            )

    receiver = dict(config.get("receiver") or {})
    interval = receiver.get("dedup_interval")
    if interval is not None:
        try:
            seconds = parse_duration(interval)
        except ValueError as exc:
            errors.append(str(exc))
        else:
            if not MIN_DEDUP_SECONDS <= seconds <= MAX_DEDUP_SECONDS:
                errors.append(
                    f"dedup_interval {interval!r} = {seconds:g}s is outside "
                    f"the bounded range {MIN_DEDUP_SECONDS}s-"
                    f"{MAX_DEDUP_SECONDS}s"
                )

    rbac = config.get("rbac")
    if rbac is not None:
        verbs = set(rbac.get("verbs") or [])
        resources = set(rbac.get("resources") or [])
        if "events" not in resources:
            errors.append("RBAC does not grant access to events")
        missing = {"get", "list", "watch"} - verbs
        if missing:
            errors.append(
                f"RBAC verbs {sorted(verbs)} miss {sorted(missing)} "
                "needed to watch events"
            )
    return errors, warnings
