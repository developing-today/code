#!/usr/bin/env bash
# Pure DATE-PROPOSE mapping for the Project #4 reconciliation pass.

project4_valid_proposal_date() {
  local value="${1:-}" normalized
  [[ "$value" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || return 1
  normalized="$(date -u -d "$value" +%F 2>/dev/null)" || return 1
  [[ "$normalized" == "$value" ]]
}

project4_coverage() { # classified count, non-Done denominator
  local classified="$1" denominator="$2" hundredths
  if ((denominator == 0)); then
    printf '0/0 (100.00%%)'
    return 0
  fi
  hundredths=$(((classified * 10000 + denominator / 2) / denominator))
  printf '%s/%s (%d.%02d%%)' "$classified" "$denominator" "$((hundredths / 100))" "$((hundredths % 100))"
}

# Classify only from the writer's already-reconciled Status. This is the
# deliberately small, deterministic policy recorded on code#1219: In Review
# is due Today, active In Progress work within a Week, and Todo within a Month.
# Quarter has no corresponding signal and remains an explicit planning choice.
project4_horizon_proposals_json() {
  local items_json="$1" repo number status horizon proposal total
  local non_done=0 classified=0 protected=0 done=0 non_issue=0
  local -a rows=()
  local assignments_json='{}' rows_json='[]' skipped coverage

  while IFS=$'\t' read -r repo number status horizon; do
    if [[ -z "$repo" || -z "$number" || "$number" == "null" ]]; then
      non_issue=$((non_issue + 1))
      continue
    fi
    if [[ "$status" == "Done" ]]; then
      done=$((done + 1))
      continue
    fi
    non_done=$((non_done + 1))
    if [[ -n "$horizon" && "$horizon" != "null" ]]; then
      protected=$((protected + 1))
      case "$horizon" in
        Today|Week|Month|Quarter) classified=$((classified + 1)) ;;
      esac
      continue
    fi
    case "$status" in
      "In Review") proposal=Today ;;
      "In Progress") proposal=Week ;;
      Todo) proposal=Month ;;
      *) continue ;;
    esac
    rows+=("$repo"$'\t'"$number"$'\t'"$status"$'\t'"$proposal")
    classified=$((classified + 1))
  done < <(jq -r '.items[] | [(.content.repository // ""), ((.content.number // "")|tostring), (.status // "UNKNOWN"), (.horizon // "")] | @tsv' <<<"$items_json")

  if [[ ${#rows[@]} -gt 0 ]]; then
    rows_json="$(printf '%s\n' "${rows[@]}" | jq -Rn '[inputs | split("\t") | {repo: .[0], number: (.[1]|tonumber), status: .[2], horizon: .[3]}]')"
    assignments_json="$(printf '%s\n' "${rows[@]}" | jq -Rn '[inputs | split("\t") | {key: (.[0] + "#" + .[1]), value: .[3]}] | from_entries')"
  fi
  total="$(jq '.items | length' <<<"$items_json")"
  skipped=$((non_done - classified))
  coverage="$(project4_coverage "$classified" "$non_done")"
  jq -cn --argjson assignments "$assignments_json" --argjson rows "$rows_json" \
    --argjson total "$total" --argjson non_done "$non_done" \
    --argjson classified "$classified" --argjson skipped "$skipped" \
    --argjson protected "$protected" --argjson done "$done" \
    --argjson non_issue "$non_issue" --arg coverage "$coverage" \
    '{assignments:$assignments,rows:$rows,summary:{total:$total,non_done:$non_done,classified:$classified,skipped:$skipped,protected:$protected,coverage:$coverage,done_skipped:$done,non_issue_skipped:$non_issue}}'
}

project4_horizon_proposal_report() {
  local result_json="$1"
  jq -r '.rows | sort_by(.repo, .number)[] | "HORIZON-PROPOSE \(.repo)#\(.number) Status=\(.status) Horizon=\(.horizon)"' <<<"$result_json"
  jq -r '.summary | "HORIZON-PROPOSE summary: total=\(.total) non_done=\(.non_done) classified=\(.classified) skipped=\(.skipped) protected=\(.protected) coverage=\(.coverage) done_skipped=\(.done_skipped) non_issue_skipped=\(.non_issue_skipped)"' <<<"$result_json"
}

# Args: status, horizon, current start date, current target date, proposal date.
# Output is either PROPOSE<TAB>Horizon<TAB>Start<TAB>Target or SKIP<TAB>reason.
project4_date_proposal() {
  local status="${1:-}" horizon="${2:-}" current_start="${3:-}" \
    current_target="${4:-}" proposal_date="${5:-}" days target

  if [[ "$status" == "Done" ]]; then
    printf 'SKIP\tdone\n'
    return 0
  fi
  if [[ -n "$current_start" || -n "$current_target" ]]; then
    printf 'SKIP\tprotected_dates\n'
    return 0
  fi
  if [[ -z "$horizon" || "$horizon" == "null" ]]; then
    printf 'SKIP\tmissing_horizon\n'
    return 0
  fi
  case "$horizon" in
    Today) days=0 ;;
    Week) days=7 ;;
    Month) days=30 ;;
    Quarter) days=90 ;;
    *) printf 'SKIP\tinvalid_horizon\n'; return 0 ;;
  esac
  if ! project4_valid_proposal_date "$proposal_date"; then
    printf 'SKIP\tinvalid_proposal_date\n'
    return 0
  fi
  target="$(date -u -d "$proposal_date + $days days" +%F)" || return 1
  printf 'PROPOSE\t%s\t%s\t%s\n' "$horizon" "$proposal_date" "$target"
}

# Render a deterministic report from item-list JSON. Existing dates on either
# field protect the pair; items without usable issue content are counted.
project4_date_proposal_report() {
  local items_json="$1" proposal_date="$2" horizon_result="${3:-}" proposal_file="${4:-}" row item_id repo number status horizon start target result
  local non_done=0 proposed=0 protected=0 classified=0 missing_horizon=0 invalid_horizon=0
  local done=0 no_issue=0
  local -a rows=()
  local assignments='{}' skipped coverage

  if [[ -n "$horizon_result" ]]; then
    assignments="$(jq -c '.assignments // {}' <<<"$horizon_result")"
    items_json="$(jq --argjson assignments "$assignments" '
      .items |= map(
        if (.content.repository? != null and .content.number? != null and ((.horizon // "") == "")) then
          (.content.repository + "#" + (.content.number|tostring)) as $key
          | if $assignments[$key] then . + {horizon:$assignments[$key]} else . end
        else . end
      )' <<<"$items_json")"
  fi

  project4_valid_proposal_date "$proposal_date" || return 2
  while IFS=$'\t' read -r item_id repo number status horizon start target; do
    if [[ -z "$repo" || -z "$number" || "$number" == "null" ]]; then
      no_issue=$((no_issue + 1))
      continue
    fi
    if [[ "$status" == "Done" ]]; then
      done=$((done + 1))
      continue
    fi
    non_done=$((non_done + 1))
    result="$(project4_date_proposal "$status" "$horizon" "$start" "$target" "$proposal_date")"
    case "$result" in
      $'SKIP\tprotected_dates') protected=$((protected + 1)); classified=$((classified + 1)) ;;
      $'SKIP\tmissing_horizon') missing_horizon=$((missing_horizon + 1)) ;;
      $'SKIP\tinvalid_horizon') invalid_horizon=$((invalid_horizon + 1)) ;;
      PROPOSE$'\t'*)
        IFS=$'\t' read -r _ horizon start target <<<"$result"
        rows+=("$item_id"$'\t'"$repo"$'\t'"$number"$'\t'"$horizon"$'\t'"$start"$'\t'"$target")
        proposed=$((proposed + 1)); classified=$((classified + 1))
        ;;
    esac
  done < <(jq -r '.items[] | [(.id // ""), (.content.repository // ""), ((.content.number // "")|tostring), (.status // "UNSET"), (.horizon // ""), (.start_date // ""), (.target_date // "")] | @tsv' <<<"$items_json")

  if [[ ${#rows[@]} -gt 0 ]]; then
    if [[ -n "$proposal_file" ]]; then
      printf '%s\n' "${rows[@]}" | LC_ALL=C sort -t$'\t' -k2,2 -k3,3n > "$proposal_file"
    fi
    while IFS=$'\t' read -r item_id repo number horizon start target; do
      printf 'DATE-PROPOSE %s#%s Horizon=%s Start=%s Target=%s\n' \
        "$repo" "$number" "$horizon" "$start" "$target"
    done < <(printf '%s\n' "${rows[@]}" | LC_ALL=C sort -t$'\t' -k2,2 -k3,3n)
  fi
  skipped=$((non_done - classified))
  coverage="$(project4_coverage "$classified" "$non_done")"
  printf 'DATE-PROPOSE summary: total=%s non_done=%s proposed=%s classified=%s skipped=%s protected=%s coverage=%s missing_horizon=%s invalid_horizon=%s done_skipped=%s non_issue_skipped=%s\n' \
    "$(jq '.items | length' <<<"$items_json")" "$non_done" "$proposed" \
    "$classified" "$skipped" "$protected" "$coverage" \
    "$missing_horizon" "$invalid_horizon" "$done" "$no_issue"
}

# Apply only the proposal plan produced from a Project snapshot. The caller
# supplies the writer so this can be exercised with a stub in tests. Dry-run
# mode is an explicit no-op; the orchestrator is the only production caller
# allowed to pass "apply".
project4_apply_date_proposals() {
  local mode="$1" proposal_file="$2" start_field_id="$3" target_field_id="$4" edit_fn="$5"
  local item_id repo number horizon start target proposed_items=0 fields_applied=0 partial_items=0 failed_items=0

  if [[ "$mode" != "apply" ]]; then
    proposed_items="$(wc -l < "$proposal_file" | tr -d ' ')"
    printf 'DATE-APPLY summary: mode=%s proposed_items=%s fields_applied=0 partial_items=0 failed_items=0\n' "$mode" "$proposed_items"
    return 0
  fi
  if [[ -z "$start_field_id" || -z "$target_field_id" ]]; then
    printf 'DATE-APPLY refused: Start date or Target date field ID is missing\n' >&2
    return 2
  fi

  while IFS=$'\t' read -r item_id repo number horizon start target; do
    [[ -n "$item_id" ]] || continue
    proposed_items=$((proposed_items + 1))
    if ! "$edit_fn" "$item_id" "$start_field_id" "$start"; then
      failed_items=$((failed_items + 1))
      printf 'DATE-APPLY failed %s#%s Start date\n' "$repo" "$number" >&2
      break
    fi
    fields_applied=$((fields_applied + 1))
    if ! "$edit_fn" "$item_id" "$target_field_id" "$target"; then
      failed_items=$((failed_items + 1))
      partial_items=$((partial_items + 1))
      printf 'DATE-APPLY partial %s#%s: Start date landed; Target date failed\n' "$repo" "$number" >&2
      break
    fi
    fields_applied=$((fields_applied + 1))
  done < "$proposal_file"

  printf 'DATE-APPLY summary: mode=%s proposed_items=%s fields_applied=%s partial_items=%s failed_items=%s\n' \
    "$mode" "$proposed_items" "$fields_applied" "$partial_items" "$failed_items"
  ((failed_items == 0))
}

# Recheck candidate item IDs immediately before applying. A value set after the
# report snapshot is protected too; missing/unreadable IDs fail closed.
project4_filter_unset_date_plan() {
  local proposal_file="$1" current_json="$2" safe_file="$3"
  local item_id repo number horizon start target current_start current_target proposed=0 safe=0 missing=0
  local -A current_items=() unset_items=()

  : > "$safe_file"
  while IFS=$'\t' read -r item_id current_start current_target; do
    [[ -n "$item_id" ]] || continue
    current_items["$item_id"]=1
    if [[ -z "$current_start" && -z "$current_target" ]]; then
      unset_items["$item_id"]=1
    fi
  done < <(jq -r 'to_entries[] | [.key, (.value.start_date // ""), (.value.target_date // "")] | @tsv' <<<"$current_json")

  while IFS=$'\t' read -r item_id repo number horizon start target; do
    [[ -n "$item_id" ]] || continue
    proposed=$((proposed + 1))
    if [[ -n "${current_items[$item_id]:-}" && -n "${unset_items[$item_id]:-}" ]]; then
      printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$item_id" "$repo" "$number" "$horizon" "$start" "$target" >> "$safe_file"
      safe=$((safe + 1))
    else
      [[ -z "${current_items[$item_id]:-}" ]] && missing=$((missing + 1))
    fi
  done < "$proposal_file"

  printf 'DATE-PREFLIGHT proposals=%s safe=%s protected_since_snapshot=%s missing_snapshot=%s\n' \
    "$proposed" "$safe" "$((proposed - safe))" "$missing"
}
