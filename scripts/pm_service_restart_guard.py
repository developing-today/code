#!/usr/bin/env python3
"""PM service restart guard (#8777).

pm-aggregator and pm-dispatch were SIGTERM'd together and never
restarted: Restart=on-failure treats SIGTERM as a clean exit, so
self-heal never fired, and both units shared an identical
ExecStart line, so one pattern-based kill took both. The guard
pins: Restart=always on both, distinct ExecStart identity, and a
sentinel that notices a down service without restarting it is a
finding, not a recovery.
"""

PM_SERVICES = ("pm-aggregator", "pm-dispatch")


def judge_unit(name, restart, exec_start):
    findings = []
    if name in PM_SERVICES and restart != "always":
        findings.append("%s Restart=%r: SIGTERM counts as clean, "
                        "self-heal never fires; need always"
                        % (name, restart))
    if not exec_start:
        findings.append("%s has no ExecStart identity" % name)
    if findings:
        return "unsafe", findings
    return "ok", findings


def judge_pair(units):
    """units: dict name -> (restart, exec_start)."""
    findings = []
    starts = {}
    for name in PM_SERVICES:
        if name not in units:
            findings.append("%s missing from unit set" % name)
            continue
        restart, exec_start = units[name]
        findings.extend(judge_unit(name, restart, exec_start)[1])
        if exec_start in starts:
            findings.append("%s and %s share ExecStart %r; one "
                            "pattern kill takes both"
                            % (starts[exec_start], name, exec_start))
        starts[exec_start] = name
    return ("unsafe" if findings else "ok"), findings


def judge_sentinel(noticed_down, restarted):
    if noticed_down and not restarted:
        return "noticed-not-healed", ("sentinel saw the service down "
                                      "and nothing restarted it")
    return "ok", ""


def _self_check():
    assert judge_unit("pm-aggregator", "on-failure", "bun run x")[0] == "unsafe"
    assert judge_unit("pm-aggregator", "always", "bun run a")[0] == "ok"
    pair = {"pm-aggregator": ("always", "bun run src/server.ts"),
            "pm-dispatch": ("always", "bun run src/server.ts")}
    assert judge_pair(pair)[0] == "unsafe"
    pair["pm-dispatch"] = ("always", "bun run src/dispatch.ts")
    assert judge_pair(pair)[0] == "ok"
    assert judge_sentinel(True, False)[0] == "noticed-not-healed"
    print("pm_service_restart_guard self-check ok")


if __name__ == "__main__":
    _self_check()
