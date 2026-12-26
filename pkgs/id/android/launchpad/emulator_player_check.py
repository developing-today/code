#!/usr/bin/env python3
"""Emulator player check for the ID Launchpad app (#24694).

Drives the debug Launchpad build on a running emulator in three steps,
each judged from the app's own logcat records:

1. Renderer baseline. PlayerProbeActivity renders a standalone local page
   in a plain WebView and checks the window's pixels. If it did not draw,
   the device's renderer is broken and no app result means anything, so
   the check stops there (exit 2).
2. Online play. The probe opens the offline player for the app the way a
   Launchpad row does; the check accepts the download prompt and waits for
   the player's page-finished record, then keeps the game running for a
   while with some taps and a swipe. A renderer-gone record is exit 3; a
   download, load or HTTP failure, or no page-finished, is exit 4.
3. Offline play. With airplane mode on, the player opens the installed
   app again, with no prompt and no network (same exit codes).

Guest console errors are counted and reported, never a failure on their
own: they are the app's, not the renderer's. Writes player-check.json and
screenshots to $GITHUB_WORKSPACE (or the cwd) and appends a summary to
$GITHUB_STEP_SUMMARY when set.

Usage: emulator_player_check.py [app-id]   (default: asteroids)
Exit: 0 ok, 1 harness problem, 2 renderer baseline failed,
      3 renderer died in the player, 4 the app did not load.

A file, not a workflow inline script, because android-emulator-runner
runs its script block line by line under /usr/bin/sh. Follows
emulator_atlas_check.py.
"""

import json
import os
import re
import subprocess
import sys
import time

WORKSPACE = os.environ.get("GITHUB_WORKSPACE", ".")
PACKAGE = "today.developing.id.launchpad.debug"
PROBE = PACKAGE + "/today.developing.id.launchpad.PlayerProbeActivity"
PROBE_TAG = "IdLaunchpadProbe"
PLAYER_TAG = "IdLaunchpadPlayer"


def adb(*args, check=False, timeout=60):
    return subprocess.run(
        ["adb", *args], capture_output=True, text=True, check=check, timeout=timeout
    )


def shell(*args, **kwargs):
    return adb("shell", *args, **kwargs).stdout.strip()


def records(tag):
    out = adb("logcat", "-d", "-v", "raw", "-s", f"{tag}:*").stdout
    return [
        line.strip()
        for line in out.splitlines()
        if line.strip() and not line.startswith("-")
    ]


def wait_record(tag, pattern, seconds):
    deadline = time.time() + seconds
    while time.time() < deadline:
        for line in records(tag):
            if re.search(pattern, line):
                return line
        time.sleep(2)
    return None


def dump():
    return adb("exec-out", "uiautomator", "dump", "/dev/tty").stdout


def center(xml, pred):
    for match in re.finditer(
        r'<node[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"[^>]*>', xml
    ):
        if pred(match.group(0)):
            x1, y1, x2, y2 = (int(match.group(i)) for i in range(1, 5))
            return (x1 + x2) // 2, (y1 + y2) // 2
    return None


def tap(point):
    adb("shell", "input", "tap", str(point[0]), str(point[1]))


def screenshot(name):
    data = subprocess.run(
        ["adb", "exec-out", "screencap", "-p"],
        capture_output=True,
        check=False,
        timeout=60,
    ).stdout
    with open(os.path.join(WORKSPACE, name), "wb") as fh:
        fh.write(data)


def resumed_activity():
    out = shell("dumpsys", "activity", "activities")
    match = re.search(r"(?:topResumedActivity|mResumedActivity)[=:].*?(\S+/\S+)", out)
    return match.group(1) if match else ""


def device():
    webview = re.search(
        r"Current WebView package \(name, version\): \(([^,]+), ([^)]+)\)",
        shell("dumpsys", "webviewupdate"),
    )
    version = re.search(r"versionName=(\S+)", shell("dumpsys", "package", PACKAGE))
    return {
        "android": shell("getprop", "ro.build.version.release"),
        "api": shell("getprop", "ro.build.version.sdk"),
        "page_size": shell("getconf", "PAGESIZE"),
        "webview": f"{webview.group(1)} {webview.group(2)}" if webview else "unknown",
        "app_version": version.group(1) if version else "unknown",
        "assets_release": os.environ.get("LAUNCHPAD_ASSET_RELEASE", "unknown"),
    }


def baseline():
    adb("logcat", "-c")
    adb("shell", "am", "start", "-W", "-n", PROBE, "--es", "mode", "baseline")
    return wait_record(PROBE_TAG, r"^baseline ", 60)


def dismiss_anr(xml):
    if "isn't responding" in xml:
        wait = center(xml, lambda n: re.search(r'text="Wait"', n) is not None)
        if wait:
            tap(wait)
        return True
    return False


def play(app, label, expect_prompt):
    """Open the player for app; return (outcome, details)."""
    adb("logcat", "-c")
    adb(
        "shell",
        "am",
        "start",
        "-W",
        "-n",
        PROBE,
        "--es",
        "mode",
        "play",
        "--es",
        "app",
        app,
    )
    prompted = False
    deadline = time.time() + 150
    finished = None
    while time.time() < deadline:
        player = records(PLAYER_TAG)
        gone = [r for r in player if r.startswith("renderer-gone ")]
        failed = [r for r in player if r.startswith(("load-error ", "http-error "))]
        finished = next(
            (r for r in player if r.startswith(f"page-finished app={app}")), None
        )
        if gone:
            return "renderer-gone", {"records": player}
        if failed:
            return "load-failed", {"records": player}
        if finished:
            break
        xml = dump()
        if dismiss_anr(xml):
            continue
        if "Could not download this offline app" in xml:
            return "download-failed", {"records": player}
        if expect_prompt and not prompted and "Download for offline play?" in xml:
            button = center(xml, lambda n: 'resource-id="android:id/button1"' in n)
            if button:
                tap(button)
                prompted = True
        time.sleep(3)
    if not finished:
        screenshot(f"player-{label}-stalled.png")
        return "no-page-finished", {
            "records": records(PLAYER_TAG),
            "prompted": prompted,
        }
    # Keep the game running with some input, then look again.
    size = re.search(r"(\d+)x(\d+)", shell("wm", "size"))
    width, height = (int(size.group(1)), int(size.group(2))) if size else (1080, 2400)
    for _ in range(3):
        tap((width // 2, height // 2))
        time.sleep(1)
    adb(
        "shell",
        "input",
        "swipe",
        str(width // 3),
        str(height * 2 // 3),
        str(width * 2 // 3),
        str(height * 2 // 3),
        "400",
    )
    time.sleep(12)
    screenshot(f"player-{label}.png")
    player = records(PLAYER_TAG)
    if any(r.startswith("renderer-gone ") for r in player):
        return "renderer-gone", {"records": player}
    front = resumed_activity()
    guest = [r for r in player if r.startswith("guest-error ")]
    details = {
        "front": front,
        "guest_errors": len(guest),
        "guest_error_sample": guest[:5],
        "prompted": prompted,
    }
    if "PlayerActivity" not in front:
        details["records"] = player
        return "player-left", details
    return "ok", details


def summarize(result, code):
    text = json.dumps(result, indent=2, sort_keys=True)
    print("RESULT " + json.dumps(result, sort_keys=True))
    with open(os.path.join(WORKSPACE, "player-check.json"), "w") as fh:
        fh.write(text + "\n")
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a") as fh:
            fh.write(
                f"## Launchpad player check (#24694): exit {code}\n\n```json\n{text}\n```\n"
            )
    return code


def main():
    app = sys.argv[1] if len(sys.argv) > 1 else "asteroids"
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,63}", app):
        print(f"emulator_player_check: bad app id {app!r}", file=sys.stderr)
        return 1
    result = {"app": app, "device": device()}
    print("DEVICE " + json.dumps(result["device"], sort_keys=True))

    line = baseline()
    result["baseline"] = line or "no record"
    print("BASELINE " + result["baseline"])
    if not line or "outcome=ok" not in line:
        screenshot("baseline-failed.png")
        return summarize(result, 2)

    codes = {"ok": 0, "renderer-gone": 3}
    for label, prompt, airplane in (("online", True, False), ("offline", False, True)):
        if airplane:
            shell("cmd", "connectivity", "airplane-mode", "enable")
            adb("shell", "am", "force-stop", PACKAGE)
            time.sleep(3)
        outcome, details = play(app, label, prompt)
        if airplane:
            shell("cmd", "connectivity", "airplane-mode", "disable")
        result[label] = {"outcome": outcome, **details}
        print(f"PLAY {label.upper()} {outcome} " + json.dumps(details, sort_keys=True))
        if outcome != "ok":
            return summarize(result, codes.get(outcome, 4))
    return summarize(result, 0)


if __name__ == "__main__":
    sys.exit(main())
