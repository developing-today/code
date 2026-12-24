#!/usr/bin/env python3
"""Emulator search check for the PM console app (#30919).

Drives the installed PM console app on a running emulator: opens its
search screen, types a query, taps Search, and polls the UI hierarchy
until the app renders its "result(s) across N sources" status
(success) or a "Search failed" status (failure). Writes ui-*.xml
dumps and screenshot-final.png to $GITHUB_WORKSPACE (or the cwd) for
the workflow's evidence artifact.

Usage: emulator_search_check.py "<query>"
Exit: 0 = results rendered, 1 = anything else.

Exists as a file (not a workflow inline script) because
android-emulator-runner executes its script block line-by-line under
/usr/bin/sh — heredocs and other multi-line constructs do not
survive it (see the pm-search check's runs under #30686). Carried
over from pkgs/pm-search/android/emulator_search_check.py, which
verified the standalone app this screen came from; the package name
and the screen under test are this app's now.
"""

import os
import re
import subprocess
import sys
import time

WORKSPACE = os.environ.get("GITHUB_WORKSPACE", ".")
PACKAGE = "today.developing.pmconsole"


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


def main():
    if len(sys.argv) != 2:
        print('usage: emulator_search_check.py "<query>"')
        return 1
    query = sys.argv[1]

    # Wait for the app's own hierarchy: under emulator load the first
    # dumps can catch a system ANR dialog ("Pixel Launcher isn't
    # responding", run 51654409693) instead of the app. Dismiss such
    # dialogs via their Wait button and keep polling.
    field = None
    deadline = time.time() + 90
    while time.time() < deadline:
        xml = dump("ui-step1.xml")
        if "isn't responding" in xml:
            wait = center(xml, lambda n: re.search(r'text="Wait"', n) is not None)
            if wait:
                tap(wait)
            time.sleep(3)
            continue
        field = center(
            xml,
            lambda n: (
                "android.widget.EditText" in n and f'package="{PACKAGE}"' in n
            ),
        )
        if field:
            break
        time.sleep(5)
    if not field:
        print("EditText not found")
        return 1
    tap(field)
    adb("shell", "input", "text", query.replace(" ", "%s"), check=True)
    time.sleep(1)

    xml = dump("ui-step2.xml")
    # The Material theme renders button text all-caps and uiautomator
    # reports the transformed text ("SEARCH"), so match loosely.
    button = center(
        xml,
        lambda n: (
            "android.widget.Button" in n
            and re.search(r'text="search"', n, re.IGNORECASE) is not None
        ),
    )
    if not button:
        print("Search button not found")
        return 1
    tap(button)

    deadline = time.time() + 180
    ok = False
    while time.time() < deadline:
        time.sleep(10)
        xml = dump("ui-poll.xml")
        if "result(s) across" in xml:
            ok = True
            break
        if "Search failed" in xml:
            print("App reported: Search failed")
            break

    with open(os.path.join(WORKSPACE, "screenshot-final.png"), "wb") as fh:
        adb("exec-out", "screencap", "-p", stdout=fh)
    print("SEARCH RENDERED RESULTS" if ok else "SEARCH DID NOT RENDER RESULTS")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
