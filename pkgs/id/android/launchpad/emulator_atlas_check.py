#!/usr/bin/env python3
"""Emulator Atlas-surface check for the ID Launchpad app (#31062).

Drives the installed Launchpad app on a running emulator: opens
the app at its launcher activity, taps the Atlas nav action to
reach the search surface (the surface itself is exported=false by
design — it takes the signed-in identity from LaunchpadActivity —
so the shell cannot start it directly; run 51720065753 died on
exactly that SecurityException), and asserts the screen renders
one of its known states (AtlasSearchScreen). In CI the build is
unconfigured — no door token is installed — so the expected state
is the not-configured message; the check also types a query and
taps Search, and the state must still render (no crash, no hang,
no call-out). A configured build would instead render its
sign-in or ready state; both are accepted states, and which one
appeared is visible in the dumped hierarchy.

Writes ui-*.xml dumps and screenshot-final.png to $GITHUB_WORKSPACE
(or the cwd) for the workflow's evidence artifact.

Usage: emulator_atlas_check.py "<query>"
Exit: 0 = the surface rendered a known state, 1 = anything else.

Exists as a file (not a workflow inline script) because
android-emulator-runner executes its script block line-by-line
under /usr/bin/sh — heredocs and other multi-line constructs do
not survive it. Follows the PM console's emulator_search_check.py
(#30919), which exists because #30686 proved a backend can pass
every seat-side check while the app path itself is broken.
"""

import os
import re
import subprocess
import sys
import time

WORKSPACE = os.environ.get("GITHUB_WORKSPACE", ".")
PACKAGE = "today.developing.id.launchpad"

# The surface's own state lines (AtlasSearchScreen.message), any of
# which proves the screen rendered. NOT_CONFIGURED is the CI
# expectation; the others are the configured build's states.
STATE_MARKERS = [
    "isn't enabled in this build",
    "Sign in to search Atlas",
    "Checking your sign-in",
    "Search Atlas across the graph",
    "Searching Atlas",
    "Atlas results",
    "No Atlas results",
    "Atlas search failed",
]


def adb(*args, **kwargs):
    return subprocess.run(["adb", *args], **kwargs)


def dump(name):
    out = adb(
        "exec-out", "uiautomator", "dump", "/dev/tty", capture_output=True, text=True
    ).stdout
    with open(os.path.join(WORKSPACE, name), "w") as fh:
        fh.write(out)
    return out


def center(xml, pred):
    for match in re.finditer(
        r'<node[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"[^>]*>', xml
    ):
        if pred(match.group(0)):
            x1, y1, x2, y2 = (int(match.group(i)) for i in range(1, 5))
            return (x1 + x2) // 2, (y1 + y2) // 2
    return None


def tap(point):
    adb("shell", "input", "tap", str(point[0]), str(point[1]), check=True)


def state_in(xml):
    return [marker for marker in STATE_MARKERS if marker in xml]


def wait_for_surface(name):
    """Poll until the Atlas surface renders a known state.

    Under emulator load the first dumps can catch a system ANR
    dialog instead of the app; dismiss those via their Wait button
    and keep polling.
    """
    deadline = time.time() + 90
    while time.time() < deadline:
        xml = dump(name)
        if "isn't responding" in xml:
            wait = center(xml, lambda n: re.search(r'text="Wait"', n) is not None)
            if wait:
                tap(wait)
            time.sleep(3)
            continue
        if PACKAGE in xml and "Search Atlas" in xml and state_in(xml):
            return xml
        time.sleep(3)
    return None


def open_surface():
    """Reach the Atlas surface through the app's own nav.

    AtlasSearchActivity is exported=false by design, so the user
    path is the only path: poll the launcher screen for the Atlas
    nav action and tap it, until the surface's own state renders.
    ANR dialogs are dismissed the way wait_for_surface does.
    """
    deadline = time.time() + 90
    while time.time() < deadline:
        xml = dump("ui-step0.xml")
        if "isn't responding" in xml:
            wait = center(xml, lambda n: re.search(r'text="Wait"', n) is not None)
            if wait:
                tap(wait)
            time.sleep(3)
            continue
        if PACKAGE in xml and "Search Atlas" in xml and state_in(xml):
            return dump("ui-step1.xml")
        nav = center(xml, lambda n: 'text="Atlas"' in n)
        if nav:
            tap(nav)
        time.sleep(3)
    return None


def main():
    if len(sys.argv) != 2:
        print('usage: emulator_atlas_check.py "<query>"')
        return 1
    query = sys.argv[1]

    xml = open_surface()
    if xml is None:
        print("FAIL: the Atlas surface never rendered a known state")
        return 1
    print("state on open:", state_in(xml))

    # Type the query into the surface's search field and tap
    # Search: in every state the screen must stay on a known state
    # afterwards — above all, an unconfigured build must not call
    # out or crash.
    field = center(xml, lambda n: "EditText" in n)
    if field is None:
        print("FAIL: no search field on the Atlas surface")
        return 1
    tap(field)
    time.sleep(1)
    adb("shell", "input", "text", query.replace(" ", "%s"), check=True)
    time.sleep(1)
    xml = dump("ui-step2.xml")
    button = center(xml, lambda n: re.search(r'text="Search Atlas"', n) is not None)
    if button:
        tap(button)
    time.sleep(4)
    xml = wait_for_surface("ui-step3.xml")
    if xml is None:
        print("FAIL: after searching, the surface left its known states")
        return 1
    print("state after search:", state_in(xml))

    adb("shell", "screencap", "-p", "/sdcard/atlas-check.png")
    adb("pull", "/sdcard/atlas-check.png", os.path.join(WORKSPACE, "screenshot-final.png"))
    print("ATLAS SURFACE RENDERED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
