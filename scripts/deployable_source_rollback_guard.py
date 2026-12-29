#!/usr/bin/env python3
"""#9450 DSP-10 deployable source integration/observability/rollback — bounded guard slice (lane MC, 2026-12-24)."""


def validate(r):
    f = []
    if not r.get("entrypoints"):
        f.append("no supported entrypoints wired")
    if not r.get("dashboard"):
        f.append("no operator dashboard")
    if not r.get("kill_switch"):
        f.append("missing kill switch")
    if not r.get("retention_policy"):
        f.append("missing retention policy")
    if not r.get("retry_policy"):
        f.append("missing retry policy")
    if not r.get("rollback_plan"):
        f.append("missing rollback plan")
    if r.get("states_reported") != [
        "designed",
        "implemented",
        "merged",
        "deployed",
        "live-verified",
        "blocked",
        "pending",
    ]:
        f.append("lifecycle states must be reported separately")
    if r.get("deployed_claimed") and not r.get("live_evidence"):
        f.append("deployed claimed without live evidence")
    if r.get("kill_switch_tested") is not True:
        f.append("kill switch untested")
    return f


GOOD = dict(
    entrypoints=["cli"],
    dashboard=True,
    kill_switch=True,
    retention_policy="30d",
    retry_policy="bounded",
    rollback_plan="revert",
    states_reported=[
        "designed",
        "implemented",
        "merged",
        "deployed",
        "live-verified",
        "blocked",
        "pending",
    ],
    deployed_claimed=False,
    kill_switch_tested=True,
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
