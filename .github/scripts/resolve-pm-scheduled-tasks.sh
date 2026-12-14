#!/usr/bin/env bash
# Resolve pm-scheduled's explicit task input or schedule fallback.
# Prints GitHub step-output key/value lines only after the full input is
# validated, so a bad explicit list cannot partially enable dispatch.
set -euo pipefail

if [[ $# -ne 2 ]]; then
  echo "usage: resolve-pm-scheduled-tasks.sh <schedule> <tasks>" >&2
  exit 2
fi

schedule="$1"
tasks_input="$2"

# A schedule is one cron expression token sequence (#23837): an
# option-like or newline/CR-bearing value is malformed, never the
# unknown-schedule all-tasks fallback, and surrounding/repeated
# whitespace must not make a known slot miss its mapping and widen
# dispatch to every task. Normalize whitespace runs before matching.
case "$schedule" in
*$'\n'* | *$'\r'*)
  printf 'resolve-pm-scheduled-tasks: schedule must be a single line\n' >&2
  exit 1
  ;;
esac
# A cron expression is printable ASCII (tab aside, normalized below):
# an NBSP/BOM/ZWSP-bearing schedule (copy-paste from docs/web) would
# stay glued to a field, miss its known-slot mapping, and widen to
# every task via the unknown-schedule fallback (#24023). Reject it
# atomically instead; unknown printable-ASCII schedules keep the
# intentional fallback. Do not echo the value: it may carry controls.
if [[ $schedule =~ [^$'\x09\x20-\x7e'] ]]; then
  printf 'resolve-pm-scheduled-tasks: schedule contains non-ASCII or control characters\n' >&2
  exit 1
fi
schedule_normalized=""
read -ra schedule_fields <<<"$schedule"
if ((${#schedule_fields[@]})); then
  schedule_normalized="${schedule_fields[*]}"
fi
case "$schedule_normalized" in
-*)
  printf "resolve-pm-scheduled-tasks: option-like schedule '%s' is not a cron expression\n" \
    "$schedule_normalized" >&2
  exit 1
  ;;
esac
schedule="$schedule_normalized"

# The task input gets the schedule's printable-ASCII check (#24053):
# a newline/CR/ANSI-bearing token was echoed raw by the unknown-token
# error (log forging), and NBSP/BOM padding got a misleading
# unknown-token message instead of a clean rejection. Reject
# atomically; do not echo the value.
if [[ $tasks_input =~ [^$'\x09\x20-\x7e'] ]]; then
  printf 'resolve-pm-scheduled-tasks: task input contains non-ASCII or control characters\n' >&2
  exit 1
fi

# Whitespace-only input means no explicit task selection. Per-token
# trimming below also handles surrounding whitespace on individual names.
tasks_input_trimmed="${tasks_input#"${tasks_input%%[![:space:]]*}"}"
tasks_input_trimmed="${tasks_input_trimmed%"${tasks_input_trimmed##*[![:space:]]}"}"

if [[ -n $tasks_input_trimmed ]]; then
  tasks=""
  remainder="$tasks_input"
  position=0

  while :; do
    ((position += 1))
    if [[ $remainder == *,* ]]; then
      token="${remainder%%,*}"
      remainder="${remainder#*,}"
      has_more=true
    else
      token="$remainder"
      has_more=false
    fi

    token="${token#"${token%%[![:space:]]*}"}"
    token="${token%"${token##*[![:space:]]}"}"
    if [[ -z $token ]]; then
      printf 'resolve-pm-scheduled-tasks: empty task token at position %d in INPUT_TASKS\n' "$position" >&2
      exit 1
    fi
    case "$token" in
    bolt | palette | suggestions) ;;
    *)
      printf "resolve-pm-scheduled-tasks: unknown task token '%s' at position %d; valid tasks: bolt, palette, suggestions\n" \
        "$token" "$position" >&2
      exit 1
      ;;
    esac

    case ",$tasks," in
    *",$token,"*)
      printf "resolve-pm-scheduled-tasks: duplicate task token '%s' at position %d\n" \
        "$token" "$position" >&2
      exit 1
      ;;
    esac
    if [[ -n $tasks ]]; then
      tasks+=,
    fi
    tasks+="$token"

    [[ $has_more == true ]] || break
  done
else
  # The quoted patterns are literal cron expressions: an unquoted '*'
  # would be interpreted as a shell glob. Empty and unknown schedules
  # intentionally select every task.
  case "$schedule" in
  # Task slots -> bolt,palette.
  "0 1 * * *") tasks="bolt,palette" ;;   # developing-today/code — 20:00 CDT (previous evening)
  "0 2 * * *") tasks="bolt,palette" ;;   # developing-today-forks/openchamber — 21:00 CDT (previous evening)
  "0 0 * * *") tasks="bolt,palette" ;;   # developing-today-forks/opencode — 19:00 CDT (previous evening)
  "0 5 * * *") tasks="bolt,palette" ;;   # dezren39/darwin-nix + dezren39/dezren39 — 00:00 CDT
  "30 13 * * *") tasks="bolt,palette" ;; # developing-today/zettel — 08:30 CDT

  # Suggestions slots -> suggestions.
  "0 13 * * *") tasks="suggestions" ;; # developing-today/code — 08:00 CDT
  "0 14 * * *") tasks="suggestions" ;; # developing-today-forks/openchamber — 09:00 CDT
  "0 15 * * *") tasks="suggestions" ;; # developing-today-forks/opencode — 10:00 CDT
  "0 16 * * *") tasks="suggestions" ;; # dezren39/darwin-nix — 11:00 CDT
  "0 17 * * *") tasks="suggestions" ;; # developing-today/zettel — 12:00 CDT
  "0 18 * * *") tasks="suggestions" ;; # dezren39/dezren39 — 13:00 CDT

  *)
    tasks="bolt,palette,suggestions"
    ;;
  esac
fi

has_bolt=false
has_palette=false
has_suggestions=false
case ",$tasks," in *",bolt,"*) has_bolt=true ;; esac
case ",$tasks," in *",palette,"*) has_palette=true ;; esac
case ",$tasks," in *",suggestions,"*) has_suggestions=true ;; esac

printf 'tasks=%s\nhas_bolt=%s\nhas_palette=%s\nhas_suggestions=%s\n' \
  "$tasks" "$has_bolt" "$has_palette" "$has_suggestions"
