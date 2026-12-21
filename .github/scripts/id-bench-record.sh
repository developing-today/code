#!/usr/bin/env bash
# Keep the producer's failure visible while retaining its partial output.
set -euo pipefail

case "${1:-}" in
  run)
    if [[ $# -lt 3 || -z $2 ]]; then
      echo "usage: id-bench-record.sh run LOG COMMAND [ARG ...]" >&2
      exit 2
    fi
    output=$2
    shift 2
    "$@" 2>&1 | tee -- "$output"
    ;;
  report-gate)
    if [[ $# -ne 3 || -z $3 ]]; then
      echo "usage: id-bench-record.sh report-gate OUTCOME SUMMARY" >&2
      exit 2
    fi
    # Actions exposes the pre-continue-on-error outcome, not conclusion.
    case "$2" in
      success) exit 0 ;;
      failure|cancelled|skipped) outcome=$2 ;;
      *) outcome=unavailable ;;
    esac
    {
      echo "## Benchmark regression report"
      echo
      echo "⚠️ The benchmark run did not complete (step outcome: $outcome), so there are no results to compare. This report is non-blocking; see the run log."
    } >> "$3"
    exit 1
    ;;
  *)
    echo "usage: id-bench-record.sh {run|report-gate} ..." >&2
    exit 2
    ;;
esac
