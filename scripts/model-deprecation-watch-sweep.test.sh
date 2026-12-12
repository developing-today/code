#!/usr/bin/env bash
# Contract tests for model-deprecation-watch-sweep.sh (#23792):
# fail-closed on fetch failure, arguments, and explicitly-empty env.
# Hermetic: a stub curl on PATH, no network.
set -u
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sweep="$here/model-deprecation-watch-sweep.sh"
tmp="$(mktemp -d)" || { echo "FAIL: mktemp -d failed" >&2; exit 1; }
[[ -n $tmp && -d $tmp ]] || { echo "FAIL: mktemp -d returned no directory" >&2; exit 1; }
trap 'rm -rf "$tmp"' EXIT
failures=0
check() { # name expected_rc actual_rc
  if [[ $2 -ne $3 ]]; then
    echo "FAIL: $1 (expected rc=$2, got rc=$3)" >&2
    failures=$((failures + 1))
  else
    echo "ok: $1"
  fi
}
mkdir -p "$tmp/bin"
# Stub curl: fails when STUB_CURL_FAIL is "all" or matches the URL.
cat >"$tmp/bin/curl" <<'STUB'
#!/usr/bin/env bash
out=""
url=""
while (($#)); do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    http*) url="$1"; shift ;;
    *) shift ;;
  esac
done
if [[ ${STUB_CURL_FAIL:-} == all || ( -n ${STUB_CURL_FAIL:-} && $url == *"$STUB_CURL_FAIL"* ) ]]; then
  echo "stub curl: $url unreachable" >&2
  exit 22
fi
printf '<html>snapshot</html>\n' >"$out"
STUB
chmod +x "$tmp/bin/curl"
run() { # extra env assignments..., then args
  PATH="$tmp/bin:$PATH" "$@"
}

# All fetches succeed: exit 0, five ok lines, five snapshots.
mkdir -p "$tmp/ok"
STUB_CURL_FAIL='' MODEL_DEPRECATION_WATCH_DIR="$tmp/ok" run bash "$sweep" 2>"$tmp/ok.err"
check "all-ok exits 0" 0 $?
check "all-ok logs five ok lines" 5 "$(grep -c '^ok ' "$tmp/ok/sweep.log")"
check "all-ok writes five snapshots" 5 "$(find "$tmp/ok/snapshots" -name '*.html' | wc -l)"

# Every fetch fails: exit 1, five FAIL lines still logged.
mkdir -p "$tmp/allfail"
STUB_CURL_FAIL=all MODEL_DEPRECATION_WATCH_DIR="$tmp/allfail" run bash "$sweep" 2>"$tmp/allfail.err"
check "all-fail exits 1" 1 $?
check "all-fail logs five FAIL lines" 5 "$(grep -c '^FAIL ' "$tmp/allfail/sweep.log")"

# One fetch fails: exit 1, the other four still attempted.
mkdir -p "$tmp/partial"
STUB_CURL_FAIL=openai.com MODEL_DEPRECATION_WATCH_DIR="$tmp/partial" run bash "$sweep" 2>"$tmp/partial.err"
check "partial-fail exits 1" 1 $?
check "partial-fail logs one FAIL line" 1 "$(grep -c '^FAIL ' "$tmp/partial/sweep.log")"
check "partial-fail logs four ok lines" 4 "$(grep -c '^ok ' "$tmp/partial/sweep.log")"

# Any argument: usage error before any write.
MODEL_DEPRECATION_WATCH_DIR="$tmp/bogus" run bash "$sweep" --bogus 2>"$tmp/bogus.err"
check "bogus argument exits 2" 2 $?
if [[ -e $tmp/bogus ]]; then
  echo "FAIL: bogus argument created the output dir" >&2
  failures=$((failures + 1))
else
  echo "ok: bogus argument writes nothing"
fi

# Explicitly-empty env: usage error, no silent $HOME default.
mkdir -p "$tmp/home"
HOME="$tmp/home" MODEL_DEPRECATION_WATCH_DIR='' run bash "$sweep" 2>"$tmp/empty.err"
check "empty env exits 2" 2 $?
if [[ -e $tmp/home/.local ]]; then
  echo "FAIL: empty env wrote under the HOME default" >&2
  failures=$((failures + 1))
else
  echo "ok: empty env writes nothing"
fi

# Unset env still defaults under HOME.
mkdir -p "$tmp/home2"
HOME="$tmp/home2" STUB_CURL_FAIL='' run env -u MODEL_DEPRECATION_WATCH_DIR bash "$sweep" 2>"$tmp/unset.err"
check "unset env exits 0" 0 $?
if [[ -f $tmp/home2/.local/share/model-deprecation-watch/sweep.log ]]; then
  echo "ok: unset env uses the HOME default"
else
  echo "FAIL: unset env did not write under the HOME default" >&2
  failures=$((failures + 1))
fi

if ((failures > 0)); then
  echo "model-deprecation-watch-sweep.test: $failures failure(s)" >&2
  exit 1
fi
echo "model-deprecation-watch-sweep.test: all checks passed"
