#!/usr/bin/env python3
"""Boot timer restore guard (#27581, lane OT slice).

After a sandbox recycle, required timers must be restored enabled+active,
retired timers must not be resurrected by restore, and lane staging must
stay off a size-bounded tmpfs path that can break autocommit. Pure
validator; umbrella stays open for live boot wiring.
"""

import sys


def validate(r):
    f = []
    if not isinstance(r, dict):
        return ["record-not-object"]
    req = r.get("required_timers")
    ret = r.get("retired_timers")
    if not isinstance(req, list) or not req:
        f.append("required-timers-missing")
        req = []
    if not isinstance(ret, list):
        f.append("retired-timers-missing")
        ret = []
    for t in req:
        if not isinstance(t, dict) or t.get("enabled") is not True:
            f.append(
                "required-timer-not-enabled:"
                + str(t.get("name") if isinstance(t, dict) else t)
            )
        elif t.get("active") is not True:
            f.append("required-timer-not-active:" + str(t.get("name")))
    req_names = {
        t.get("name")
        for t in req
        if isinstance(t, dict) and isinstance(t.get("name"), str)
    }
    for t in ret:
        if isinstance(t, dict) and (
            t.get("enabled") is True or t.get("active") is True
        ):
            f.append("retired-timer-resurrected:" + str(t.get("name")))
        if isinstance(t, dict) and t.get("name") in req_names:
            f.append("timer-both-required-and-retired:" + str(t.get("name")))
    if r.get("restore_order") != "disable-retired-after-ensure":
        f.append("restore-order-unsafe")
    staging = r.get("staging_path", "")
    if not isinstance(staging, str) or staging.startswith("/tmp/") or staging == "/tmp":
        f.append("staging-on-tmpfs")
    cap = r.get("staging_cap_bytes")
    if not isinstance(cap, (int, float)) or isinstance(cap, bool) or cap <= 0:
        f.append("staging-cap-missing")
    elif cap > 2_000_000_000:
        f.append("staging-cap-over-bound")
    if r.get("prune_unlanded_staging") is not False:
        f.append("prune-may-delete-unlanded")
    if r.get("post_boot_verified") is not True:
        f.append("post-boot-not-verified")
    return f


# sandbox-state-backup.timer and sandbox-home-backup.timer are actively restored
# early on boot by scripts/muse/init.sh:145-162 (hatch-personal#69); no
# retirement ruling exists in developing-today/code (dezren39/hatch-personal#483
# is inaccessible from this repo), so do not list them under retired_timers.
GOOD = {
    "required_timers": [
        {"name": "autocommit.timer", "enabled": True, "active": True},
        {"name": "sandbox-state-backup.timer", "enabled": True, "active": True},
        {"name": "sandbox-home-backup.timer", "enabled": True, "active": True},
    ],
    "retired_timers": [
        {"name": "legacy-retired-example.timer", "enabled": False, "active": False}
    ],
    "restore_order": "disable-retired-after-ensure",
    "staging_path": "/home/hatch/workspace/staging",
    "staging_cap_bytes": 500_000_000,
    "prune_unlanded_staging": False,
    "post_boot_verified": True,
}


def main():
    x = validate(GOOD)
    if x:
        print("FAIL", x)
        return 1
    print("boot_timer_restore_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
