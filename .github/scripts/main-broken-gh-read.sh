#!/usr/bin/env bash
# Bounded retry for read-only GitHub requests in main-broken. Mutating
# `gh` commands must not use this helper: replaying a write can duplicate it.
main_broken_gh_read() {
  local command="${1:-}"
  local subcommand="${2:-}"
  case "$command:$subcommand" in
  api:*)
    # All current API calls here use gh's default GET method. Refuse any
    # explicit method override so this retry cannot replay a write.
    for arg in "$@"; do
      case "$arg" in
      -X | --method | --method=* | -X* | -f | --field | --field=* | -F | --raw-field | --raw-field=* | --input | --input=* | -f* | -F*)
        echo "main-broken-gh-read: request method/body overrides are not allowed" >&2
        return 2
        ;;
      esac
    done
    ;;
  issue:list | pr:list) ;;
  *)
    echo "main-broken-gh-read: only gh api (GET), gh issue list, and gh pr list are read-only here" >&2
    return 2
    ;;
  esac

  local max_attempts=4
  local attempt=1
  local delay=2
  local status
  local stdout_file
  local stderr_file
  stdout_file="$(mktemp)" || return
  stderr_file="$(mktemp)" || {
    rm -f "$stdout_file"
    return 1
  }
  while ((attempt <= max_attempts)); do
    : >"$stdout_file"
    : >"$stderr_file"
    if gh "$@" >"$stdout_file" 2>"$stderr_file"; then
      if [ -s "$stderr_file" ]; then
        cat "$stderr_file" >&2
      fi
      cat "$stdout_file"
      rm -f "$stdout_file" "$stderr_file"
      return 0
    else
      status=$?
    fi

    if [ -s "$stderr_file" ]; then
      cat "$stderr_file" >&2
    fi
    if ! grep -Eiq 'API rate limit exceeded|secondary rate limit|HTTP[[:space:]]+429' "$stderr_file"; then
      rm -f "$stdout_file" "$stderr_file"
      return "$status"
    fi
    if ((attempt == max_attempts)); then
      echo "main-broken-gh-read: GitHub API remained rate-limited after $attempt attempts" >&2
      rm -f "$stdout_file" "$stderr_file"
      return "$status"
    fi

    # Small jitter prevents simultaneous watcher firings from retrying as
    # the same burst. Retries are bounded and only match rate-limit errors.
    sleep "$((delay + RANDOM % 3))"
    delay=$((delay * 2))
    attempt=$((attempt + 1))
  done
  rm -f "$stdout_file" "$stderr_file"
  return 1
}
