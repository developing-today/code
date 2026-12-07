#!/usr/bin/env python3
"""Fix-ups: GraphQL removeBlockedBy for 4 edges; label-remove retry for 15344/15342."""

import subprocess, json, time

FLEET = "/home/hatch/tools/fleet"
REPO = "developing-today/code"


def gh(args, timeout=240):
    r = subprocess.run(
        [FLEET, "gh"] + args,
        capture_output=True,
        text=True,
        timeout=timeout,
        cwd="/home/hatch",
    )
    return r.returncode, r.stdout.strip(), r.stderr.strip()


def node_id(n):
    rc, out, err = gh(["api", f"repos/{REPO}/issues/{n}", "--jq", ".node_id"])
    return out if rc == 0 else None


pairs = [(14987, 14978), (14987, 14985), (14952, 14948), (14862, 14861)]
ids = {}
for a, b in pairs:
    for n in (a, b):
        if n not in ids:
            ids[n] = node_id(n)
            print("node_id", n, ids[n], flush=True)
            time.sleep(1)

for a, b in pairs:
    q = (
        'mutation { removeBlockedBy(input: {issueId: "%s", blockingIssueId: "%s"}) { issue { number } } }'
        % (ids[a], ids[b])
    )
    rc, out, err = gh(["api", "graphql", "-f", "query=" + q])
    print("removeBlockedBy", a, "->", b, "rc=", rc, (out or err)[:200], flush=True)
    time.sleep(1)

# verify edges now
for n in (14987, 14952, 14862):
    rc, out, err = gh(
        [
            "api",
            f"repos/{REPO}/issues/{n}/dependencies/blocked_by",
            "--jq",
            "[.[].number]",
        ]
    )
    print("blocked_by now", n, out or err, flush=True)
    time.sleep(1)

# label state on 15344 / 15342
for n in (15344, 15342):
    rc, out, err = gh(["api", f"repos/{REPO}/issues/{n}", "--jq", "[.labels[].name]"])
    print("labels now", n, out or err, flush=True)
    time.sleep(1)
    if "status/in-progress" in out:
        rc2, out2, err2 = gh(
            [
                "issue",
                "edit",
                str(n),
                "--repo",
                REPO,
                "--remove-label",
                "status/in-progress",
            ]
        )
        print(
            "issue edit remove-label", n, "rc=", rc2, (out2 or err2)[:200], flush=True
        )
        time.sleep(1)
        rc3, out3, err3 = gh(
            ["api", f"repos/{REPO}/issues/{n}", "--jq", "[.labels[].name]"]
        )
        print("labels after", n, out3 or err3, flush=True)
        time.sleep(1)
print("FIXUP DONE")
