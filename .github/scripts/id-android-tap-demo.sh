#!/usr/bin/env bash
# id-android-tap-demo.sh: the #1831 S3c tap demo on an Android emulator.
#
# A live `/id-world/1` host serves the tic-tac-toe app on the runner; the
# id Android shell on an emulator connects to it, a tap on the host view is
# relayed back, and the board changes. Three modes, one per workflow step:
#
#   build-apk   cargo-ndk + Gradle :app:assembleDebug (the Rust bridge is
#               built by the Gradle preBuild hook)
#   start-host  build and start the live_host example in the background;
#               write its address and join capability to $RUNNER_TEMP
#   drive       on a booted emulator: install, connect, tap a cell, probe a
#               long press and two drags, and write screenshots, logcat and
#               evidence.md into $ID_TAP_DEMO_OUT (default id-android-tap-demo)
#
# Needs a GitHub-hosted Ubuntu runner (Android SDK + NDK, JDK 17, rustup)
# and, for `drive`, adb with one emulator attached.
set -euo pipefail

usage() { echo "usage: id-android-tap-demo.sh build-apk|start-host|drive" >&2; }
if [[ $# -ne 1 ]]; then
  usage
  exit 2
fi
mode=$1
# Validate the mode before any filesystem side effect: a usage error
# must not create the output directory (#23864).
case $mode in
build-apk | start-host | drive) ;;
*)
  usage
  exit 2
  ;;
esac

# Symlink anchor (#24082): resolve the script file before anchoring
# the repo root, or a symlinked invocation builds/writes in the
# decoy tree beside the symlink. Fail closed before any side effect.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path || ! -f $script_path ]]; then
  # %q: a newline-bearing invocation path must not forge a verdict
  # or workflow-command line at column 0 (#24188).
  printf 'id-android-tap-demo: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
  exit 2
fi
repo=$(cd "$(dirname "$script_path")/../.." && pwd)
idroot="$repo/pkgs/id"
out="${ID_TAP_DEMO_OUT:-$repo/id-android-tap-demo}"
tmp="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
host_env="$tmp/id-tap-demo-host.env"
host_log="$out/host.log"
apk="$idroot/android/app/build/outputs/apk/debug/app-debug.apk"
pkg=org.developingtoday.id
mkdir -p "$out"

# The host address/capability flow into host.env, a ::add-mask::
# workflow command, and single-quoted `adb shell input text`. Only a
# single line from a conservative charset is safe in all three: a
# newline forges workflow commands / extra host.env keys, and a
# quote breaks out of the device-shell quoting (#23864). The charset
# is only what live_host can emit (#24086): the address is
# <endpoint-id>@10.0.2.2:<port> and the capability is minted as
# <id>.<lowercase hex>, so `~ + / =` and a leading `-` have no
# legitimate source — and `input text` typing of those symbols is
# keymap-dependent, so the typed value could differ from the value
# that was validated and masked. `%` stays excluded, so the `%s`
# space encoding of `input text` can never occur either.
valid_token() { [[ $1 =~ ^[A-Za-z0-9][A-Za-z0-9._@:-]*$ ]]; }
valid_addr() {
  [[ $1 =~ ^[A-Za-z0-9][A-Za-z0-9._-]*@([0-9]+)\.([0-9]+)\.([0-9]+)\.([0-9]+):([0-9]+)$ ]] || return 1
  local octet
  for octet in "${BASH_REMATCH[@]:1:4}"; do
    # Length first: a huge digit string would wrap bash arithmetic.
    ((${#octet} <= 3 && 10#$octet <= 255)) || return 1
  done
  ((${#BASH_REMATCH[5]} <= 5 && 10#${BASH_REMATCH[5]} >= 1 && 10#${BASH_REMATCH[5]} <= 65535))
}
valid_cap() { [[ $1 =~ ^[0-9]+\.[0-9a-f]+$ ]]; }

# extract_one <prefix> <file>: print the value iff exactly one line
# carries the prefix; fail otherwise (duplicates forge keys). The
# prefix is literal, never a regex: interpolating it into grep/sed
# patterns let a `.` in the prefix match e.g. `addrX=` lines and
# undermine the exactly-one guard (#23985).
extract_one() {
  awk -v prefix="$1" '
    index($0, prefix) == 1 { count++; value = substr($0, length(prefix) + 1) }
    END { if (count != 1) exit 1; print value }
  ' "$2"
}

# require_regular <path> <label>: refuse a pre-planted FIFO/device/
# symlink where a plain file is truncated, grepped, or read — opening
# a FIFO blocks forever instead of failing closed (#23985).
require_regular() {
  if [[ -L $1 ]] || { [[ -e $1 ]] && [[ ! -f $1 ]]; }; then
    # %q: $1 is built from $ID_TAP_DEMO_OUT / $RUNNER_TEMP, so a
    # newline in either env path would forge a PASS/workflow-command
    # line if echoed raw (#24188).
    printf 'id-android-tap-demo: %s is not a regular file: %q\n' "$2" "$1" >&2
    exit 2
  fi
}

build_apk() {
  cd "$idroot"
  rustup show active-toolchain || rustup toolchain install
  rustup target add aarch64-linux-android x86_64-linux-android
  command -v cargo-ndk >/dev/null || cargo install --locked cargo-ndk --version 4.1.2
  export JAVA_HOME="${JAVA_HOME_17_X64:-${JAVA_HOME_21_X64:-${JAVA_HOME:-}}}"
  export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-}}"
  [[ -n $JAVA_HOME && -n ${ANDROID_HOME:-} && -n $ANDROID_NDK_HOME ]] || {
    echo "id-android-tap-demo: JAVA_HOME, ANDROID_HOME and ANDROID_NDK_HOME must be set" >&2
    exit 2
  }
  local version=8.11.1 dir="$tmp/gradle-dist"
  local gradle="$dir/gradle-$version/bin/gradle"
  if [[ ! -x $gradle ]]; then
    mkdir -p "$dir"
    local zip="$dir/gradle-$version-bin.zip"
    curl -fsSL -o "$zip" "https://services.gradle.org/distributions/gradle-$version-bin.zip"
    local want
    want=$(curl -fsSL "https://services.gradle.org/distributions/gradle-$version-bin.zip.sha256")
    echo "$want  $zip" | sha256sum -c - >/dev/null
    unzip -q -o "$zip" -d "$dir"
  fi
  # Maven Central answers runners with 429 Too Many Requests at busy
  # times (runs 47069663661, 47071173525); what resolved stays in the
  # Gradle cache, so a later attempt asks for less.
  local attempt
  for attempt in 1 2 3 4; do
    if "$gradle" --no-daemon --console=plain -p "$idroot/android" :app:assembleDebug; then
      break
    fi
    ((attempt < 4)) || exit 1
    echo "id-android-tap-demo: Gradle attempt $attempt failed; retrying in $((attempt * 90)) s" >&2
    sleep $((attempt * 90))
  done
  [[ -s $apk ]] || {
    printf 'id-android-tap-demo: Gradle produced no APK at %q\n' "$apk" >&2
    exit 1
  }
  bash "$idroot/android/check-android-shell.sh"
  # Android 15+ devices may use 16 KB pages; refuse an APK whose native
  # libraries would not load or install on them (#29451).
  python3 -m unittest discover -s "$idroot/android/tests"
  python3 "$idroot/android/check-16kb-alignment.py" "$apk"
}

start_host() {
  cd "$idroot"
  # A failed start must not leave a previous run's host.env for a
  # later drive step to pick up.
  require_regular "$host_log" "host.log"
  rm -f "$host_env"
  : >"$host_log"
  cargo build --locked --release -p id-android-remote --example live_host
  nohup "$idroot/target/release/examples/live_host" >"$host_log" 2>&1 &
  echo $! >"$tmp/id-tap-demo-host.pid"
  disown
  for _ in $(seq 1 60); do
    if grep -q '^Host ready' "$host_log"; then
      local addr cap
      addr=$(extract_one 'ANDROID_ENDPOINT_ADDR=' "$host_log") || break
      cap=$(extract_one 'ANDROID_JOIN_CAPABILITY=' "$host_log") || break
      valid_addr "$addr" && valid_cap "$cap" || break
      # The capability is a bearer secret for this throwaway host: keep
      # it out of the log and the uploaded host.log.
      echo "::add-mask::$cap"
      sed -i '/^ANDROID_JOIN_CAPABILITY=/d' "$host_log"
      printf 'addr=%s\ncap=%s\n' "$addr" "$cap" >"$host_env"
      echo "live host ready at $addr"
      return 0
    fi
    sleep 1
  done
  echo "id-android-tap-demo: the live host did not get ready" >&2
  cat "$host_log" >&2
  exit 1
}

# ui desc|text|exact <needle>: print "x1 y1 x2 y2 text" for the first node
# whose content-desc equals (or, for an empty field, whose hint or shown
# hint contains), whose text contains, or whose text equals the needle,
# ignoring case: a Button's all-caps style reaches uiautomator as the
# transformed text ("CONNECT" for "Connect"; run 47075590393).
# The last dump is kept in $out/ui-dump.xml for a failed run.
ui() {
  timeout 60 adb exec-out uiautomator dump /dev/tty 2>/dev/null >"$out/ui-dump.raw" || true
  python3 -I -c '
import re, sys, xml.etree.ElementTree as ET
kind, needle, path, keep = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
raw = open(path, "rb").read()
# uiautomator follows the XML with a line of its own; keep only the
# document, from "<hierarchy" through "</hierarchy>".
start = raw.find(b"<hierarchy")
end = raw.find(b"</hierarchy>", max(start, 0))
if start < 0 or end < 0:
    sys.exit(1)
doc = raw[start:end + len(b"</hierarchy>")]
open(keep, "wb").write(doc)
root = ET.fromstring(doc.decode("utf-8", "replace"))
for node in root.iter("node"):
    text = node.get("text") or ""
    desc = node.get("content-desc") or ""
    hint = node.get("hint") or ""
    hit = {"desc": desc == needle or (needle and needle in hint), "text": needle in text, "exact": text.casefold() == needle.casefold()}[kind]
    if hit:
        # Strict bounds (#23938): findall(r"\d+") dropped minus signs
        # (negative bounds silently flipped), tracebacked on !=4 ints,
        # and let huge coordinates wrap bash tap arithmetic. A matching
        # node with malformed/out-of-range bounds is skipped, never
        # tapped at a guessed point.
        m = re.fullmatch(
            r"\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]",
            (node.get("bounds") or "").strip(),
        )
        if m:
            x1, y1, x2, y2 = map(int, m.groups())
            if 0 <= x1 < x2 <= 100000 and 0 <= y1 < y2 <= 100000:
                print(x1, y1, x2, y2, (node.get("text") or "").replace("\n", "\\n"))
                sys.exit(0)
sys.exit(1)
' "$1" "$2" "$out/ui-dump.raw" "$out/ui-dump.xml"
}

# wait_ui <kind> <needle> <seconds>
wait_ui() {
  local deadline=$((SECONDS + $3))
  while ((SECONDS < deadline)); do
    if ui "$1" "$2"; then return 0; fi
    sleep 1
  done
  return 1
}

tap_center() {
  local x1 y1 x2 y2 _rest
  read -r x1 y1 x2 y2 _rest <<<"$1"
  adb shell input tap $(((x1 + x2) / 2)) $(((y1 + y2) / 2))
}

# launch_app: start the app the way the launcher does. Since Android 12
# Back on a task's root activity only moves the task to the background,
# but only when that activity was started with the MAIN/LAUNCHER intent;
# a bare `am start -n` lets Back finish it and lose the typed fields.
launch_app() {
  adb shell am start "$@" -a android.intent.action.MAIN \
    -c android.intent.category.LAUNCHER -n "$pkg/.MainActivity"
}

# Set when hide_keyboard had to bring the app back; the form may have
# lost what was typed, so drive fills it again.
relaunched=0

# hide_keyboard: close the soft keyboard if dumpsys says one is up. On
# the API 35 image dumpsys can report a keyboard that is not on screen,
# and Back then leaves the app (#29451). Bring the app back to the front
# when it is not there.
hide_keyboard() {
  # Capture before matching: under pipefail, grep -q exiting early can
  # fail the pipe with SIGPIPE and read as "no match".
  local ime_state
  ime_state=$(adb shell dumpsys input_method) || return 0
  [[ $ime_state == *mInputShown=true* ]] || return 0
  adb shell input keyevent 4
  sleep 1
  app_in_front && return 0
  echo "id-android-tap-demo: Back left the app; bringing it back to the front" >&2
  relaunched=1
  launch_app >/dev/null
  sleep 2
  app_in_front || {
    echo "id-android-tap-demo: the app did not come back to the front" >&2
    return 1
  }
}

app_in_front() {
  local activities
  activities=$(adb shell dumpsys activity activities) || return 1
  [[ $(grep -E 'mResumedActivity|topResumedActivity' <<<"$activities") == *"$pkg/"* ]]
}

# screen_summary: what the last dump held, for the job log. The artifact
# upload is not always reachable, so a missing field must explain itself
# here: an empty dump (uiautomator never saw the screen go idle), another
# app's window (a crash or system dialog) or the form under other labels.
# Typed text is left out; only labels, hints, classes and bounds print.
screen_summary() {
  echo "--- last UI dump ($(wc -c <"$out/ui-dump.raw" 2>/dev/null || echo 0) bytes raw)"
  python3 -I -c '
import sys, xml.etree.ElementTree as ET
raw = open(sys.argv[1], "rb").read()
start, end = raw.find(b"<hierarchy"), raw.find(b"</hierarchy>")
if start < 0 or end < 0:
    tail = raw[-300:].decode("utf-8", "replace").strip()
    print("no hierarchy in the dump; uiautomator said:", tail or "(nothing)")
    sys.exit(0)
root = ET.fromstring(raw[start:end + len(b"</hierarchy>")].decode("utf-8", "replace"))
nodes = list(root.iter("node"))
print(len(nodes), "nodes; packages:", ", ".join(sorted({n.get("package") or "?" for n in nodes})))
for node in nodes[:60]:
    label = node.get("content-desc") or node.get("hint") or ""
    cls = (node.get("class") or "").rsplit(".", 1)[-1]
    shown = "" if cls == "EditText" else (node.get("text") or "")[:60].replace("\n", " ")
    if label or shown:
        print(" ", cls, repr(label), repr(shown), node.get("bounds"))
' "$out/ui-dump.raw" || true
  # When the app is gone, say whether its process died and why: the crash
  # buffer holds Java exceptions and native tombstones (the 16 KB-page
  # leg of #29451 lost the app seconds after launch).
  echo "--- app process: $(adb shell pidof "$pkg" 2>/dev/null | tr -d '\r' || true)"
  echo "--- crash log"
  adb logcat -d -b crash 2>/dev/null | tail -80 || true
  echo "--- app and runtime log"
  adb logcat -d 2>/dev/null | grep -aE "IdRemote|AndroidRuntime|DEBUG  |libc  |linker|$pkg" | grep -av uiautomator | tail -60 || true
  echo "--- process deaths and memory kills"
  adb logcat -d -b all 2>/dev/null | grep -aE "has died|lowmemorykiller|lmkd|Killing [0-9]+:|am_kill|am_proc_died|Force removing" | tail -30 || true
}

# dismiss_system_dialogs: on a slow first boot the emulator's own apps,
# usually Pixel Launcher, can raise an "isn't responding" dialog that
# covers the app under test, so no form field is visible (#29577). Tap
# Wait on such a dialog, a few times at most, and carry on.
dismiss_system_dialogs() {
  local button i
  for i in 1 2 3 4 5; do
    ui text "responding" >/dev/null || return 0
    button=$(ui exact "Wait") || return 0
    echo "id-android-tap-demo: dismissing a system 'isn't responding' dialog" >&2
    tap_center "$button"
    sleep 2
  done
}

# keystore_probe: run the debug-only KeystoreProbeActivity, which makes an
# Ed25519 key in Android Keystore and signs and verifies with it (#22205),
# keep its record and judge it with scripts/android_keystore_ed25519_evidence.py.
# The verdict is evidence about the device, not a demo failure.
keystore_probe() {
  adb logcat -c || true
  adb shell am start -W -n "$pkg/.KeystoreProbeActivity" >/dev/null || {
    echo "id-android-tap-demo: could not start the Keystore probe" >&2
    return 0
  }
  local line="" i
  for i in $(seq 1 15); do
    line=$(adb logcat -d -s IdKeystoreProbe:I 2>/dev/null | grep -a 'record {' | tail -1 || true)
    [[ -n $line ]] && break
    sleep 1
  done
  [[ -n $line ]] || {
    echo "id-android-tap-demo: the Keystore probe logged no record" >&2
    return 0
  }
  printf '%s\n' "${line#*record }" >"$out/keystore-ed25519.json"
  python3 -I - "$repo/scripts" "$out/keystore-ed25519.json" <<'PY' | tee "$out/keystore-ed25519-verdict.json"
import json, sys
sys.path.insert(0, sys.argv[1])
import android_keystore_ed25519_evidence as evidence
record = json.load(open(sys.argv[2]))
print(json.dumps({"record": record, "judgement": evidence.evaluate(record)}, sort_keys=True))
PY
}

# fill <content-desc> <hint text> <value> [verify]: type the value and,
# unless verify is "no" (a masked field reads back as dots), read the
# field back. A system dialog that opens mid-typing takes the rest of
# the keystrokes (#29577: the address arrived without "@IP:port"), so a
# field that does not read back as typed is cleared and typed again.
fill() {
  # The value is single-quoted for the device shell below; refuse
  # anything that could break out of that quoting (#23864).
  valid_token "$3" || {
    echo "id-android-tap-demo: refusing to type a non-token value into '$1'" >&2
    return 1
  }
  local node attempt shown
  for attempt in 1 2 3; do
    dismiss_system_dialogs
    node=$(wait_ui desc "$1" 30) || node=$(ui text "$2") || {
      echo "id-android-tap-demo: no field labelled '$1' (screen kept in ui-dump.xml)" >&2
      adb exec-out screencap -p >"$out/field-missing.png" || true
      screen_summary >&2
      return 1
    }
    tap_center "$node"
    sleep 1
    if ((attempt > 1)); then
      # Clear what the earlier attempt left: end of line, then delete.
      adb shell input keyevent 123 $(printf '67 %.0s' $(seq 1 200))
    fi
    adb shell input text "'$3'"
    hide_keyboard
    [[ ${4:-yes} == no ]] && return 0
    dismiss_system_dialogs
    shown=$(ui desc "$1" | cut -d' ' -f5-) || shown=""
    [[ $shown == "$3" ]] && return 0
    echo "id-android-tap-demo: '$1' read back as '${shown:0:80}', typing it again (attempt $attempt)" >&2
  done
  echo "id-android-tap-demo: '$1' never read back as typed" >&2
  screen_summary >&2
  return 1
}

board_text() {
  ui text "plays=" | cut -d' ' -f5-
}

# probe <name> <adb input args...>: run one gesture on the surface and
# record whether the board changed.
probe() {
  local name=$1
  shift
  local before after
  before=$(board_text)
  adb shell input "$@"
  sleep 3
  after=$(board_text)
  local changed=no
  [[ $before != "$after" ]] && changed=yes
  printf '| %s | `adb shell input %s` | `%s` | `%s` | %s |\n' "$name" "$*" "$before" "$after" "$changed" >>"$out/probes.md"
}

drive() {
  # Every artifact drive writes under $out is opened by redirect,
  # printf >>, or Python write_text: a pre-planted FIFO hangs the
  # step forever (the shell opens the redirect before `timeout`
  # execs) and a symlink redirects the write outside $out. Refuse
  # non-regular artifacts up front, before any adb call (#24024).
  local artifact
  for artifact in ui-dump.raw ui-dump.xml probes.md evidence.md \
    keystore-ed25519.json keystore-ed25519-verdict.json \
    field-missing.png connect-failed.png before.png after.png \
    after-probes.png logcat.txt app-log.txt; do
    require_regular "$out/$artifact" "$artifact"
  done
  require_regular "$host_env" "host.env"
  [[ -f $host_env && -s $host_env ]] || {
    echo "id-android-tap-demo: run start-host first" >&2
    exit 2
  }
  local addr cap
  addr=$(extract_one 'addr=' "$host_env") || {
    echo "id-android-tap-demo: host.env must carry exactly one addr= line" >&2
    exit 2
  }
  cap=$(extract_one 'cap=' "$host_env") || {
    echo "id-android-tap-demo: host.env must carry exactly one cap= line" >&2
    exit 2
  }
  valid_addr "$addr" && valid_cap "$cap" || {
    echo "id-android-tap-demo: host.env address/capability is not a plain token" >&2
    exit 2
  }
  adb wait-for-device
  local release sdk page_size
  release=$(adb shell getprop ro.build.version.release | tr -d '\r')
  sdk=$(adb shell getprop ro.build.version.sdk | tr -d '\r')
  page_size=$(adb shell getconf PAGE_SIZE | tr -d '\r')
  [[ $sdk =~ ^[0-9]+$ ]] || sdk=unknown
  [[ $page_size =~ ^[0-9]+$ ]] || page_size=unknown
  echo "device: Android $release (API $sdk), $page_size-byte memory pages"
  # A 16 KB-page run (#29451) proves the native libraries load on such a
  # kernel only if the emulator really runs one.
  if [[ -n ${ID_TAP_DEMO_PAGE_SIZE:-} && $page_size != "$ID_TAP_DEMO_PAGE_SIZE" ]]; then
    echo "id-android-tap-demo: expected $ID_TAP_DEMO_PAGE_SIZE-byte pages, the device reports $page_size" >&2
    exit 1
  fi
  # Ask Android not to show crash and "isn't responding" dialogs over the
  # app; dismiss_system_dialogs handles any that still appear.
  adb shell settings put global hide_error_dialogs 1 || true
  # The default log buffer rotates within seconds under uiautomator's
  # polling, which lost the line saying why the app's process died.
  adb logcat -G 16M || true
  adb install -r "$apk"
  adb logcat -c
  launch_app -W
  sleep 3

  # A Back that left the app (#29451) can cost the fields already typed,
  # so fill the whole form again until one pass needs no relaunch.
  local pass
  for pass in 1 2 3; do
    relaunched=0
    fill "World host address" "Node ID" "$addr"
    fill "World name" "World name" "lobby"
    fill "World join capability" "Join capability" "$cap" no
    ((relaunched == 0)) && break
    echo "id-android-tap-demo: the app was brought back while filling; filling the form again (pass $pass)" >&2
  done
  local connect
  connect=$(ui exact "Connect") || {
    echo "id-android-tap-demo: no Connect button" >&2
    exit 1
  }
  tap_center "$connect"
  if ! wait_ui text "Connected to live app" 90 || ! wait_ui text "plays=" 30; then
    adb exec-out screencap -p >"$out/connect-failed.png" || true
    adb logcat -d >"$out/logcat.txt" || true
    echo "id-android-tap-demo: the app did not show the live view" >&2
    # Put the why in the job log too: the screen's text, the app's own
    # log lines and the host's last lines (the capability is masked).
    echo "--- screen text" >&2
    python3 -I -c '
import sys, xml.etree.ElementTree as ET
for node in ET.parse(sys.argv[1]).getroot().iter("node"):
    text = node.get("text") or node.get("content-desc") or ""
    if text:
        print(" ", node.get("class", "").rsplit(".", 1)[-1], repr(text[:300]))
' "$out/ui-dump.xml" >&2 || true
    echo "--- app log" >&2
    grep -iE 'IdRemote|id_android|org\.developingtoday|panic|AndroidRuntime' "$out/logcat.txt" | tail -60 >&2 || true
    echo "--- host log" >&2
    tail -40 "$host_log" >&2 || true
    exit 1
  fi

  local surface x1 y1 x2 y2 before
  surface=$(ui text "plays=")
  read -r x1 y1 x2 y2 before <<<"$surface"
  echo "surface bounds [$x1,$y1][$x2,$y2] view: $before"
  adb exec-out screencap -p >"$out/before.png"

  # Cell 0 is the first character of the first line: with the surface's
  # monospace top-left layout it sits a few pixels in from the corner.
  local cx=$((x1 + 6)) cy=$((y1 + 12))
  adb shell input tap "$cx" "$cy"
  local after="" deadline=$((SECONDS + 30))
  while ((SECONDS < deadline)); do
    after=$(board_text || true)
    [[ -n $after && $after != "$before" ]] && break
    sleep 0.5
  done
  adb exec-out screencap -p >"$out/after.png"
  echo "after tap: $after"

  printf '| Gesture | Command | Board before | Board after | Changed |\n|---|---|---|---|---|\n' >"$out/probes.md"
  # One monospace cell is about 0.6 em; the surface text is 16 sp.
  local density cw
  density=$(adb shell wm density | sed -n 's/.*density: *\([0-9]*\).*/\1/p' | tail -1)
  # Bound the density before arithmetic (#23938): an unbounded digit
  # string wraps bash arithmetic negative/small, and 0 makes cw=0 so
  # every probe lands on one cell and reports changed=no vacuously.
  if [[ -z $density ]]; then
    density=420
  elif ! [[ $density =~ ^[0-9]{1,4}$ ]] || ((10#$density < 72 || 10#$density > 2000)); then
    echo "id-android-tap-demo: implausible display density: $density" >&2
    exit 1
  fi
  cw=$((16 * density * 6 / 1600))
  ((cw > 0)) || {
    echo "id-android-tap-demo: computed cell width is not positive (density $density)" >&2
    exit 1
  }
  probe "long press on cell 1 (800 ms)" swipe $((x1 + cw + cw / 2)) "$cy" $((x1 + cw + cw / 2)) "$cy" 800
  probe "slow drag from cell 2 to cell 3 (600 ms)" swipe $((x1 + 2 * cw + cw / 2)) "$cy" $((x1 + 3 * cw + cw / 2)) "$cy" 600
  probe "quick drag from cell 5 to cell 6 (80 ms)" swipe $((x1 + 5 * cw + cw / 2)) "$cy" $((x1 + 6 * cw + cw / 2)) "$cy" 80
  probe "vertical scroll over the surface (300 ms)" swipe $(((x1 + x2) / 2)) $((y1 + (y2 - y1) * 3 / 4)) $(((x1 + x2) / 2)) $((y1 + (y2 - y1) / 4)) 300
  adb exec-out screencap -p >"$out/after-probes.png"

  adb logcat -d >"$out/logcat.txt"
  grep -a 'IdRemote' "$out/logcat.txt" >"$out/app-log.txt" || true
  keystore_probe

  python3 -I - "$out" "$before" "$after" "$sdk" "$page_size" <<'PY'
import json, pathlib, re, sys
out, before, after = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3]
sdk, page_size = sys.argv[4], sys.argv[5]
lines = (out / "app-log.txt").read_text(errors="replace").splitlines()
tap = next((l for l in lines if "tap relayed" in l), None)
tap_ms = int(re.search(r"uptimeMs=(\d+)", tap).group(1)) if tap else None
shown = None
if tap_ms is not None:
    for l in lines:
        m = re.search(r"view shown uptimeMs=(\d+) text=(.*)", l)
        if m and int(m.group(1)) >= tap_ms:
            shown = (int(m.group(1)), m.group(2))
            break
latency = shown[0] - tap_ms if shown else None
changed = bool(after) and after != before
def keystore_section(out):
    path = out / "keystore-ed25519-verdict.json"
    if not path.is_file():
        return "## Android Keystore Ed25519 (#22205)\n\nThe probe logged no record.\n"
    result = json.loads(path.read_text())
    record, judgement = result["record"], result["judgement"]
    keys = ("api_level", "device_kind", "keystore_backed", "security_level",
            "software_fallback", "signature_bytes", "sign_verify_ok", "verify_provider",
            "public_key_algorithm", "error_step", "error")
    rows = "\n".join(f"| {k} | `{record[k]}` |" for k in keys if k in record)
    reasons = "; ".join(judgement["reasons"])
    return (
        "## Android Keystore Ed25519 (#22205)\n\n"
        f"Verdict: **{judgement['verdict']}** ({reasons})\n\n"
        "| Field | Value |\n|---|---|\n" + rows + "\n"
    )


md = [
    "# Android tap relay on an emulator (#1831 S3c)",
    "",
    f"The id Android shell on an API {sdk} x86_64 emulator with {page_size}-byte memory",
    "pages joined the runner's live",
    "`/id-world/1` host (tic-tac-toe, `live_host` example) over Iroh at",
    "`node-id@10.0.2.2:port`, and a tap on the first board cell was relayed back.",
    "",
    f"- Board before the tap: `{before}`",
    f"- Board after the tap: `{after}`",
    f"- The view changed: {'yes' if changed else 'no'}",
    f"- App log for the tap: `{tap.split('IdRemote', 1)[-1].lstrip(': ') if tap else 'none'}`",
    f"- Tap-to-view latency: {f'{latency} ms' if latency is not None else 'not measured'}"
    " (from the app relaying the tap to the app first showing the new view; the shell"
    " polls the session every 500 ms, so this includes up to one poll interval)",
    "",
    "## Other gestures",
    "",
    "The shell relays every touch sample through the design's gesture translator",
    "(#1831 S3d): press, drag_move per cell change, long_press after 500 ms held",
    "still, and release, classified as a click when the finger was down under",
    "250 ms without moving. The guest plays a cell only on a click.",
    "",
    (out / "probes.md").read_text(),
    keystore_section(out),
    "![Before the tap](before.png)",
    "",
    "![After the tap](after.png)",
    "",
]
(out / "evidence.md").write_text("\n".join(md))
print("\n".join(md))
sys.exit(0 if changed else 1)
PY
}

case $mode in
build-apk) build_apk ;;
start-host) start_host ;;
drive) drive ;;
*)
  usage
  exit 2
  ;;
esac
