#!/usr/bin/env bash
# One-shot local schedule pause. Never creates, runs, cancels or deletes a task.
set -euo pipefail
if [[ $# -ne 1 || ! -x $1 ]]; then
  echo "usage: $0 <openchamber-cli>" >&2
  exit 2
fi
oc=$1
status=""
for _ in {1..10}; do
  if status=$(timeout 8 "$oc" schedule status --json 2>/dev/null) &&
    jq -e '.status == "ok" and (.enabledScheduledTasksCount | type == "number")' <<<"$status" >/dev/null; then
    break
  fi
  status=""
  sleep 2
done
if [[ -z $status ]]; then
  echo "OpenChamber schedule status unavailable; cannot confirm pause" >&2
  exit 1
fi
if jq -e '.enabledScheduledTasksCount == 0' <<<"$status" >/dev/null; then
  echo "OPENCHAMBER_AGENT_WORK_PAUSED enabled=0"
  exit 0
fi
projects=$(timeout 12 "$oc" projects --json)
jq -e '.status == "ok" and (.projects | type == "array") and all(.projects[]; (.id | type == "string" and length > 0))' <<<"$projects" >/dev/null
while IFS= read -r project; do
  tasks=$(timeout 12 "$oc" schedule list --project "$project" --json)
  jq -e '.status == "ok" and (.tasks | type == "array") and all(.tasks[]; (.enabled | type == "boolean") and (.id | type == "string" and length > 0))' <<<"$tasks" >/dev/null
  while IFS= read -r task; do
    [[ -n $task ]] || continue
    result=$(timeout 12 "$oc" schedule disable --project "$project" --task "$task" --json)
    jq -e '.status == "ok"' <<<"$result" >/dev/null
  done < <(jq -r '.tasks[] | select(.enabled) | .id' <<<"$tasks")
done < <(jq -r '.projects[].id' <<<"$projects")
status=$(timeout 12 "$oc" schedule status --json)
jq -e '.status == "ok" and .enabledScheduledTasksCount == 0' <<<"$status" >/dev/null
echo "OPENCHAMBER_AGENT_WORK_PAUSED enabled=0"
