#!/usr/bin/env bash
set -euo pipefail
base=$(cd "$(dirname "$0")" && pwd)
testdir=$(mktemp -d)
trap 'rm -rf "$testdir"' EXIT
export OC_MOCK_STATE="$testdir/state"
cat >"$testdir/openchamber" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
state=$(cat "$OC_MOCK_STATE")
case "$1 $2" in
  'schedule status')
    printf '{"status":"ok","enabledScheduledTasksCount":%s}\n' "$state";;
  'projects --json')
    echo '{"status":"ok","projects":[{"id":"one"},{"id":"two"}]}';;
  'schedule list')
    if [[ $4 == one && $state == 2 ]]; then
      echo '{"status":"ok","tasks":[{"id":"x","enabled":true},{"id":"kept","enabled":false}]}'
    elif [[ $4 == two && $state == 1 ]]; then
      echo '{"status":"ok","tasks":[{"id":"y","enabled":true}]}'
    else
      echo '{"status":"ok","tasks":[]}'
    fi;;
  'schedule disable')
    [[ "$4:$6" == 'one:x' || "$4:$6" == 'two:y' ]]
    printf '%s' "$((state-1))" > "$OC_MOCK_STATE"
    echo '{"status":"ok"}';;
  *) echo "forbidden method $1 $2" >&2; exit 9;;
esac
MOCK
chmod +x "$testdir/openchamber"
echo 2 >"$OC_MOCK_STATE"
bash "$base/agent-work-pause-openchamber.sh" "$testdir/openchamber" | grep -qx 'OPENCHAMBER_AGENT_WORK_PAUSED enabled=0'
test "$(cat "$OC_MOCK_STATE")" = 0
bash "$base/agent-work-pause-openchamber.sh" "$testdir/openchamber" | grep -qx 'OPENCHAMBER_AGENT_WORK_PAUSED enabled=0'
echo AMD_AGENT_WORK_PAUSE_TEST_OK
