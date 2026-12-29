#!/usr/bin/env python3
"""Pod Security Standards x hostUsers:false audit (#26555).

Models how the PSS profiles (privileged/baseline/restricted) interact with
user-namespaced pods (``hostUsers: false``, KEP-127). Key interactions:

* ``hostUsers: false`` maps container UIDs into an unprivileged host UID
  range, so container root is not host root -- but PSS ``restricted`` still
  judges the *container* UID: ``runAsNonRoot: true`` and a non-zero
  ``runAsUser`` remain required. User namespaces do not waive them.
* A user-namespaced pod cannot share host namespaces (hostNetwork/PID/IPC)
  and hostPath volumes are unsafe/incompatible, so those combinations are
  divergences regardless of profile.
* Root (``runAsUser: 0``) without a user namespace is host root; under
  baseline that is tolerated by PSS but flagged here as an accepted-risk
  divergence so the audit records it explicitly.

The audit is read-only: it lists each workload with its PSS profile and
hostUsers usage and reports divergences; it changes no configuration.
Refs #21513.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field

PROFILES = ("privileged", "baseline", "restricted")


@dataclass
class Workload:
    name: str
    pss_enforce: str | None = None  # namespace pod-security enforce label
    host_users: bool | None = None  # spec.hostUsers; None = unset (true)
    run_as_non_root: bool | None = None
    run_as_user: int | None = None
    allow_privilege_escalation: bool | None = None
    capabilities_drop: tuple[str, ...] = ()
    seccomp_profile: str | None = None
    privileged: bool = False
    host_network: bool = False
    host_pid: bool = False
    host_ipc: bool = False
    host_path: bool = False


@dataclass
class AuditRow:
    name: str
    pss_profile: str
    host_users: bool
    divergences: list[str] = field(default_factory=list)

    @property
    def ok(self) -> bool:
        return not self.divergences


def audit_workload(w: Workload) -> AuditRow:
    profile = w.pss_enforce or "privileged"
    host_users = True if w.host_users is None else w.host_users
    row = AuditRow(name=w.name, pss_profile=profile, host_users=host_users)
    d = row.divergences

    if profile not in PROFILES:
        d.append(f"unknown-pss-profile:{profile}")
        return row

    # User-namespace incompatibilities apply under every profile.
    if not host_users:
        for flag, label in (
            (w.host_network, "hostNetwork"),
            (w.host_pid, "hostPID"),
            (w.host_ipc, "hostIPC"),
        ):
            if flag:
                d.append(f"hostusers-false-with-{label}")
        if w.host_path:
            d.append("hostusers-false-with-hostPath")
        if w.privileged:
            d.append("hostusers-false-with-privileged")

    if profile in ("baseline", "restricted"):
        if w.privileged:
            d.append("privileged-container")
        if w.host_network or w.host_pid or w.host_ipc:
            d.append("host-namespace-shared")

    if profile == "restricted":
        # Judged on the container UID even inside a user namespace.
        if w.run_as_non_root is not True:
            d.append("restricted-requires-runAsNonRoot")
        if w.run_as_user == 0:
            d.append("restricted-runAsUser-0")
        if w.allow_privilege_escalation is not False:
            d.append("restricted-requires-allowPrivilegeEscalation-false")
        if "ALL" not in {c.upper() for c in w.capabilities_drop}:
            d.append("restricted-requires-drop-ALL-capabilities")
        if w.seccomp_profile not in ("RuntimeDefault", "Localhost"):
            d.append("restricted-requires-seccomp-RuntimeDefault-or-Localhost")
        if w.host_path:
            d.append("restricted-hostPath-volume")

    # Container root that is also host root: PSS baseline tolerates it,
    # restricted already flagged it; record it as an explicit divergence
    # everywhere else so acceptance is a decision, not an oversight.
    if w.run_as_user == 0 and host_users and profile != "restricted":
        d.append("runAsUser-0-without-user-namespace")

    return row


def audit(workloads: list[Workload]) -> list[AuditRow]:
    return [audit_workload(w) for w in workloads]


def main() -> int:
    rows = audit(
        [
            Workload(
                name="example-restricted-userns",
                pss_enforce="restricted",
                host_users=False,
                run_as_non_root=True,
                run_as_user=10001,
                allow_privilege_escalation=False,
                capabilities_drop=("ALL",),
                seccomp_profile="RuntimeDefault",
            )
        ]
    )
    print(
        json.dumps(
            [
                {
                    "name": r.name,
                    "pss_profile": r.pss_profile,
                    "host_users": r.host_users,
                    "divergences": r.divergences,
                }
                for r in rows
            ],
            indent=2,
        )
    )
    return 0 if all(r.ok for r in rows) else 1


if __name__ == "__main__":
    raise SystemExit(main())
