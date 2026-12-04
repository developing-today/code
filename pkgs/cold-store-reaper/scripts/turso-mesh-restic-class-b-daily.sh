#!/usr/bin/env bash
# Daily class-B Turso mesh invocation. The full command line is parsed
# strictly before launching Turso, the Restic runner, or any helper.
set -euo pipefail

usage_error() {
  printf 'turso-mesh-restic-class-b-daily: %s\n' "$1" >&2
  printf 'usage: turso-mesh-restic-class-b-daily.sh (--date YYYY-MM-DD | --today)\n' >&2
  exit 2
}

date_value=""
date_mode=""
while (($#)); do
  case "$1" in
  --date)
    [[ -z $date_mode ]] || usage_error '--date and --today are mutually exclusive and may appear only once'
    (($# >= 2)) || usage_error '--date requires YYYY-MM-DD'
    [[ -n $2 && $2 != --* ]] || usage_error '--date requires YYYY-MM-DD'
    date_mode='explicit'
    date_value="$2"
    shift 2
    ;;
  --today)
    [[ -z $date_mode ]] || usage_error '--date and --today are mutually exclusive and may appear only once'
    date_mode='today'
    shift
    ;;
  *) usage_error "unexpected argument: $1" ;;
  esac
done

[[ -n $date_mode ]] || usage_error 'one of --date or --today is required'
if [[ $date_mode == 'explicit' ]]; then
  [[ $date_value =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || usage_error '--date must be YYYY-MM-DD'
else
  date_value='2030-01-01'
fi

printf 'turso-mesh-restic-class-b-daily: not implemented\n' >&2
exit 78
