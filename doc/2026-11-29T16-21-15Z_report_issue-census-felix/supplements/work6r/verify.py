#!/usr/bin/env python3
import json, subprocess, os

FLEET = os.path.expanduser("~/tools/fleet")
REPO = "developing-today/code"
# issue -> labels that must be ABSENT now
ABSENT = {
    2294: ["status/parked", "queue/parked"],
    2179: ["status/in-review"],
    2177: ["status/blocked", "queue/blocked"],
    1925: ["status:to-do"],
    1877: ["status:to-do"],
    1813: ["status:to-do"],
    1658: ["status/in-review"],
    1480: ["status/in-progress", "status/parked"],
    1929: ["priority/normal"],
    1927: ["priority/normal"],
    1889: ["priority/normal"],
    1887: ["priority/normal"],
    1884: ["priority/normal"],
    1858: ["priority/normal"],
    1280: ["priority/medium"],
    1083: ["status/needs-triage"],
    730: ["status/in-review"],
}
# issue -> labels that must be PRESENT now
PRESENT = {
    2263: ["status/triaged"],
    2227: ["status/in-progress"],
    2171: ["kind/infrastructure"],
    1892: ["kind/design"],
    1877: ["status/triaged"],
    1255: ["status/blocked"],
    1096: ["status/blocked"],
    1095: ["status/blocked"],
    1092: ["status/blocked"],
    1087: ["status/blocked"],
    1083: ["status/blocked"],
    1280: ["priority/high"],
    1929: ["priority/low"],
    1884: ["priority/low"],
}
EDGES = {
    1813: [1810],
    1811: [1095, 1096],
    1255: [1253],
    1106: [1098],
    1105: [1104],
    1101: [1100],
    794: [795],
}


def gh(*args):
    r = subprocess.run(
        [FLEET, "gh", "api", *args],
        capture_output=True,
        text=True,
        cwd=os.path.expanduser("~"),
    )
    return r.stdout


bad = []
for n in sorted(set(list(ABSENT) + list(PRESENT))):
    labs = json.loads(
        gh(f"repos/{REPO}/issues/{n}/labels", "--jq", "[.[].name]") or "[]"
    )
    for l in ABSENT.get(n, []):
        if l in labs:
            bad.append(f"{n}: {l} STILL PRESENT")
    for l in PRESENT.get(n, []):
        if l not in labs:
            bad.append(f"{n}: {l} MISSING")
    print(n, "ok" if not any(str(n) in b for b in bad) else "CHECK")
for n, blockers in EDGES.items():
    deps = json.loads(
        gh(f"repos/{REPO}/issues/{n}/dependencies/blocked_by", "--jq", "[.[].number]")
        or "[]"
    )
    for b in blockers:
        if b not in deps:
            bad.append(f"{n}: edge ->{b} MISSING (has {deps})")
    print(n, "edges:", deps)
print("PROBLEMS:", bad if bad else "none")
