#!/usr/bin/env python3
"""Pod init-container idempotency and scheduling-budget audit (#27338).

Init containers re-run on every Pod restart, so a non-idempotent init
step (appending to a file, ``mkdir`` without ``-p``, ``ln -s`` without
``-f``, creating a database user unconditionally) corrupts state or
wedges the Pod on its second start.  This audit requires each init
container to either carry an explicit idempotency attestation -- the
Pod annotation ``init-container-idempotency: "<name>=verified,..."``
-- or show a recognizable guard in its command (existence check,
``mkdir -p``, ``IF NOT EXISTS``, ``ON CONFLICT``, ...), and flags
known append/create-without-guard patterns outright.

It also checks the scheduling side: a Pod's effective request is not
the sum of its app containers.  Init containers run sequentially
before the apps, so the scheduler must fit the *peak* -- the largest
init-container request (plus any restartable-init sidecars, which run
alongside the apps) versus the app sum.  A high-peak init container
silently inflates the Pod's scheduling footprint; the audit computes
the effective request, requires init requests to be declared (an
undeclared request makes the peak unverifiable), and checks the
effective request against an optional declared budget.

Input is plain dicts shaped like a Pod spec; no YAML library needed.
"""

from __future__ import annotations

import re
import sys

ANNOTATION = "init-container-idempotency"

# Command fragments that mutate state in a way that breaks or
# duplicates work when the init container re-runs after a restart.
_NON_IDEMPOTENT = [
    (r">>", "appends to a file; every restart adds another copy"),
    (r"\btee\s+(-a|--append)\b", "tee --append duplicates content on restart"),
    (r"\bmkdir\b(?![^|;&]*\s-p\b)", "mkdir without -p fails when the directory already exists"),
    (r"\bln\s+-s\b(?![^|;&]*\s-f\b)", "ln -s without -f fails when the link already exists"),
    (r"\b(useradd|adduser|groupadd|addgroup)\b", "account creation fails when the account already exists"),
    (r"\bcreatedb\b", "createdb fails when the database already exists"),
    (r"\bCREATE\s+(TABLE|DATABASE|USER|ROLE|INDEX)\b(?![^;]*IF\s+NOT\s+EXISTS)", "CREATE without IF NOT EXISTS fails on re-run"),
]

# Fragments that show the author thought about re-running.
_GUARDS = [
    r"\bmkdir\s+(-p|--parents)\b",
    r"\b(test\s+-[efd]|\[\s+!?\s*-[efd])",
    r"\bIF\s+NOT\s+EXISTS\b",
    r"\bON\s+CONFLICT\b",
    r"\|\|\s*true\b",
    r"\bflock\b",
]

_CPU_RE = re.compile(r"^(\d+(?:\.\d+)?)(m?)$")
_MEM_RE = re.compile(r"^(\d+(?:\.\d+)?)(Ki|Mi|Gi|Ti|Pi|Ei|K|M|G|T|P|E)?$")
_MEM_MULT = {
    None: 1,
    "K": 10**3, "M": 10**6, "G": 10**9, "T": 10**12,
    "P": 10**15, "E": 10**18,
    "Ki": 1024, "Mi": 1024**2, "Gi": 1024**3, "Ti": 1024**4,
    "Pi": 1024**5, "Ei": 1024**6,
}


def parse_cpu(value):
    """Parse a Kubernetes CPU quantity into millicores (float)."""
    if isinstance(value, (int, float)):
        return float(value) * 1000
    match = _CPU_RE.match(str(value).strip())
    if not match:
        raise ValueError("unparseable cpu quantity {!r}".format(value))
    amount = float(match.group(1))
    return amount if match.group(2) == "m" else amount * 1000


def parse_memory(value):
    """Parse a Kubernetes memory quantity into bytes (int)."""
    if isinstance(value, (int, float)):
        return int(value)
    match = _MEM_RE.match(str(value).strip())
    if not match:
        raise ValueError("unparseable memory quantity {!r}".format(value))
    return int(float(match.group(1)) * _MEM_MULT[match.group(2)])


def _requests(container):
    req = (container.get("resources") or {}).get("requests") or {}
    parsed = {}
    if "cpu" in req:
        parsed["cpu"] = parse_cpu(req["cpu"])
    if "memory" in req:
        parsed["memory"] = parse_memory(req["memory"])
    return parsed


def _is_sidecar(container):
    return container.get("restartPolicy") == "Always"


def effective_requests(pod):
    """Effective Pod request per resource (cpu millicores, memory bytes).

    max(app sum + sidecar sum, largest non-sidecar init + sidecar sum),
    per resource.  Resources nobody requested are omitted.
    """
    spec = pod.get("spec") or pod
    apps = spec.get("containers") or []
    inits = spec.get("initContainers") or []
    sidecars = [c for c in inits if _is_sidecar(c)]
    plain_inits = [c for c in inits if not _is_sidecar(c)]
    effective = {}
    for resource in ("cpu", "memory"):
        app_sum = sum(_requests(c).get(resource, 0) for c in apps)
        sidecar_sum = sum(_requests(c).get(resource, 0) for c in sidecars)
        init_peak = max(
            (_requests(c).get(resource, 0) for c in plain_inits),
            default=0,
        )
        value = max(app_sum + sidecar_sum, init_peak + sidecar_sum)
        if value:
            effective[resource] = value
    return effective


def _attested(pod):
    annotations = (pod.get("metadata") or {}).get("annotations") or {}
    raw = annotations.get(ANNOTATION) or ""
    names = set()
    for entry in raw.split(","):
        entry = entry.strip()
        if entry.endswith("=verified"):
            names.add(entry[: -len("=verified")].strip())
    return names


def _command_text(container):
    parts = list(container.get("command") or []) + list(
        container.get("args") or []
    )
    return " ".join(str(p) for p in parts)


def audit_pod(pod, budget=None):
    """Return findings for one Pod dict.

    ``budget`` optionally declares the scheduling budget the Pod must
    fit, e.g. ``{"cpu": "2", "memory": "4Gi"}`` in quantity syntax.
    """
    spec = pod.get("spec") or pod
    findings = []
    inits = spec.get("initContainers") or []
    attested = _attested(pod)
    for container in inits:
        name = container.get("name") or "<unnamed>"
        text = _command_text(container)
        for pattern, why in _NON_IDEMPOTENT:
            if re.search(pattern, text, re.IGNORECASE):
                findings.append(
                    "init container {!r}: {} -- init containers "
                    "re-run on every Pod restart".format(name, why)
                )
        guarded = any(re.search(p, text, re.IGNORECASE) for p in _GUARDS)
        if name not in attested and not guarded:
            findings.append(
                "init container {!r} has no idempotency evidence: "
                "attest it via the {} annotation "
                "({}=verified) or guard the command so a restart "
                "re-run is a no-op".format(name, ANNOTATION, name)
            )
        req = _requests(container)
        for resource in ("cpu", "memory"):
            if resource not in req:
                findings.append(
                    "init container {!r} declares no {} request; its "
                    "scheduling peak is unverifiable".format(name, resource)
                )
        image = str(container.get("image") or "")
        if not image or image.endswith(":latest") or (
            ":" not in image.rsplit("/", 1)[-1]
            and "@" not in image
        ):
            findings.append(
                "init container {!r} image {!r} is untagged or "
                ":latest; a restart may silently run different "
                "code".format(name, image)
            )
    effective = effective_requests(pod)
    if budget:
        for resource, limit_raw in budget.items():
            limit = (
                parse_cpu(limit_raw)
                if resource == "cpu"
                else parse_memory(limit_raw)
            )
            if effective.get(resource, 0) > limit:
                findings.append(
                    "effective Pod {} request {} exceeds declared "
                    "budget {} ({}); the init-container peak, not "
                    "the app sum, sets the scheduling footprint".format(
                        resource,
                        effective.get(resource, 0),
                        limit_raw,
                        limit,
                    )
                )
    return findings


def _self_check():
    pod = {
        "metadata": {
            "annotations": {ANNOTATION: "migrate=verified"}
        },
        "spec": {
            "containers": [
                {
                    "name": "app",
                    "image": "app:1.2.3",
                    "resources": {
                        "requests": {"cpu": "500m", "memory": "512Mi"}
                    },
                }
            ],
            "initContainers": [
                {
                    "name": "migrate",
                    "image": "migrate:1.2.3",
                    "command": ["sh", "-c", "mkdir -p /data && migrate up"],
                    "resources": {
                        "requests": {"cpu": "1", "memory": "1Gi"}
                    },
                }
            ],
        },
    }
    assert audit_pod(pod, budget={"cpu": "2", "memory": "4Gi"}) == []
    assert effective_requests(pod)["cpu"] == 1000
    bad = {
        "spec": {
            "containers": pod["spec"]["containers"],
            "initContainers": [
                {
                    "name": "seed",
                    "image": "seed",
                    "command": ["sh", "-c", "echo x >> /data/seed"],
                }
            ],
        }
    }
    assert audit_pod(bad)
    print("k8s_init_container_audit self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
