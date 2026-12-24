#!/usr/bin/env python3
"""Usage: pm-search-emulator-check.py (no arguments)."""

import argparse
import os
import re
import subprocess
import sys
import time


def adb(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(["adb", *args], check=True, text=True, capture_output=True)


def dump(name: str) -> str:
    out = adb("exec-out", "uiautomator", "dump", "/dev/tty").stdout
    with open(name, "w", encoding="utf-8") as f:
        f.write(out)
    return out


def center(xml: str, pred) -> tuple[int, int] | None:
    for match in re.finditer(
        r'<node[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"[^>]*>', xml
    ):
        node = match.group(0)
        if pred(node):
            x1, y1, x2, y2 = (int(match.group(i)) for i in range(1, 5))
            return (x1 + x2) // 2, (y1 + y2) // 2
    return None


def main() -> int:
    # Strict no-argument contract, parsed before any subprocess or file write.
    argparse.ArgumentParser(description=__doc__).parse_args()

    workspace = os.environ["GITHUB_WORKSPACE"]
    adb("install", "-r", f"{workspace}/PM-emulator.apk")
    adb("shell", "am", "start", "-n", "today.developing.pm/.MainActivity")
    time.sleep(5)

    xml = dump("ui-step1.xml")
    field = center(xml, lambda node: "android.widget.EditText" in node)
    if not field:
        print("EditText not found")
        return 1

    adb("shell", "input", "tap", str(field[0]), str(field[1]))
    query = os.environ["PM_SEARCH_QUERY"].replace(" ", "%s")
    adb("shell", "input", "text", query)
    time.sleep(1)

    xml = dump("ui-step2.xml")
    button = center(
        xml,
        lambda node: (
            'text="search"' in node.lower() and "android.widget.Button" in node
        ),
    )
    if not button:
        print("Search button not found")
        return 1

    adb("shell", "input", "tap", str(button[0]), str(button[1]))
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

    subprocess.run(
        ["adb", "exec-out", "screencap", "-p"],
        stdout=open("screenshot-final.png", "wb"),
        check=True,
    )
    print("SEARCH RENDERED RESULTS" if ok else "SEARCH DID NOT RENDER RESULTS")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
