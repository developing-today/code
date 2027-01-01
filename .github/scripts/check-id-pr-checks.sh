#!/usr/bin/env bash
# Guard the id PR gate against flake-check drift (#300).
#
# id-check.yml builds an explicit list of fast checks (id-pr-checks.txt)
# instead of the full `nix flake check`, so a NEW check added to
# pkgs/id/flake.nix would silently get no PR coverage until someone
# remembered to list it. This script compares the flake's check names
# against the list and fails, naming the offenders in both directions:
#
#   - in the flake but not listed and not excluded -> unlisted check
#   - listed but no longer defined by the flake    -> stale entry
#
# List entries are names, so the listed set is normalised before the
# comparison (#6881): CR line endings and surrounding whitespace are
# stripped, and a name listed twice is reported as a duplicate by
# name — never as a stale entry (the raw comm sets misread the extra
# copy that way, and a trailing space or CRLF read as simultaneous
# unlisted+stale errors for one well-formed entry).
#
# The exclusion list below is the ONLY place it lives: the `default`
# aggregate (it re-runs the listed set in one derivation), the heavy
# checks in id-e2e-nightly.yml, and the aggregate test recipes. The
# nightly matrix runs Chromium and Firefox separately. The basic checks
# cover test, test-web and test-int through test-unit, test-shard-0/1/2/3,
# test-web-unit and test-web-typecheck (#869). All crash-gate names
# resolve to a shared suite running the aggregate plus all four filtered
# recipes (#29822). The split filters still have a coverage guard.
# check-crash-gate-coverage.sh runs in the same guard job and fails,
# naming the test, when an #[ignore]d crash test matches none of the
# split filters (#1635).
#
# Usage: check-id-pr-checks.sh [list-file]
# For tests, ID_FLAKE_CHECKS_FILE names a file with one flake check
# name per line to compare against instead of evaluating the flake.
set -euo pipefail

# Resolve symlinks before anchoring (#23948): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  printf 'check-id-pr-checks: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
  exit 2
fi
repo_root="$(cd "$(dirname "$script_path")/../.." && pwd)"
if [ "$#" -gt 1 ] || { [ "$#" -eq 1 ] && { [ -z "$1" ] || [ ! -f "$1" ]; }; }; then
  echo "usage: check-id-pr-checks.sh [list-file]" >&2
  exit 2
fi
# Set-but-empty is a usage error too (#23843): treating it as unset
# silently falls through to live flake evaluation and certifies
# against that instead of the caller's intended fixture.
if [[ -n ${ID_FLAKE_CHECKS_FILE+set} && ! -f $ID_FLAKE_CHECKS_FILE ]]; then
  printf 'check-id-pr-checks: ID_FLAKE_CHECKS_FILE %q is not a regular file\n' "$ID_FLAKE_CHECKS_FILE" >&2
  exit 2
fi
list_file="${1:-$repo_root/.github/scripts/id-pr-checks.txt}"

excluded=(
  default
  test-e2e
  nixos-serve
  nixos-world-host
  nixos-e2e
  nixos-playwright-e2e
  nixos-playwright-e2e-chromium
  nixos-playwright-e2e-firefox
  nixos-integration
  test
  test-web
  test-int
  crash-gate
  planted-bug-check
)

# normalise_names: read names on stdin, print one clean name per line —
# CR stripped, surrounding whitespace trimmed, blanks and comments
# dropped. Used for both the fixture flake set and the listed set so
# cosmetic file-format differences never read as different checks.
normalise_names() {
  sed -e 's/\r$//' -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' |
    grep -v -e '^#' -e '^$' || true
}

if [[ -n ${ID_FLAKE_CHECKS_FILE+set} ]]; then
  flake_checks="$(normalise_names <"$ID_FLAKE_CHECKS_FILE" | sort -u)"
else
  flake_checks="$(
    nix eval --raw "$repo_root/pkgs/id#checks.x86_64-linux" \
      --apply 'checks: builtins.concatStringsSep "\n" (builtins.attrNames checks)' |
      sort
  )"
fi

excluded_sorted="$(printf '%s\n' "${excluded[@]}" | sort)"
expected="$(comm -23 <(printf '%s\n' "$flake_checks") <(printf '%s\n' "$excluded_sorted"))"
listed_raw="$(normalise_names <"$list_file")"
duplicates="$(printf '%s\n' "$listed_raw" | grep -v '^$' | sort | uniq -d || true)"
listed="$(printf '%s\n' "$listed_raw" | grep -v '^$' | sort -u || true)"

unlisted="$(comm -23 <(printf '%s\n' "$expected") <(printf '%s\n' "$listed"))"
stale="$(comm -13 <(printf '%s\n' "$expected") <(printf '%s\n' "$listed"))"

failed=0
# Vacuous-pass guard (#23747): zero expected or zero listed checks
# means the enumeration or the list collapsed — certifying that as a
# match would green a PR gate with no checks in it.
if [[ -z $expected ]]; then
  failed=1
  echo "::error::pkgs/id flake enumeration yielded no non-excluded checks — refusing to certify an empty PR gate."
fi
if [[ -z $listed ]]; then
  failed=1
  printf '::error::%q lists no checks — refusing to certify an empty PR gate.\n' "${list_file#"$repo_root"/}"
fi
if [[ -n $duplicates ]]; then
  failed=1
  while IFS= read -r name; do
    printf "::error::%q lists '%q' more than once — remove the duplicate entry.\n" "${list_file#"$repo_root"/}" "$name"
  done <<<"$duplicates"
fi
if [[ -n $unlisted ]]; then
  failed=1
  while IFS= read -r name; do
    printf "::error::pkgs/id flake check '%q' is not in %q — add it to the PR gate list, or to the exclusion list in check-id-pr-checks.sh if it belongs in the nightly only.\n" "$name" "${list_file#"$repo_root"/}"
  done <<<"$unlisted"
fi
if [[ -n $stale ]]; then
  failed=1
  while IFS= read -r name; do
    printf "::error::%q lists '%q', which pkgs/id/flake.nix no longer defines — remove or rename the entry.\n" "${list_file#"$repo_root"/}" "$name"
  done <<<"$stale"
fi
if [[ $failed -ne 0 ]]; then
  exit 1
fi

# Validate the default matrix assignment, since a mention in a comment
# or conditional cannot schedule a missing heavy check. Fixture-only
# invocations deliberately supply a synthetic flake with no nightly.
if [[ -z ${ID_FLAKE_CHECKS_FILE+set} ]]; then
  python3 - "$repo_root/.github/workflows/id-e2e-nightly.yml" "$flake_checks" "${excluded[@]}" <<'PY'
import json
import re
import sys
from pathlib import Path

nightly, flake, *excluded = sys.argv[1:]
aggregates = {"default", "test", "test-web", "test-int", "crash-gate", "nixos-playwright-e2e"}
heavy = set(excluded) - aggregates
source = Path(nightly).read_text(encoding="utf-8")
defaults = re.findall(r"(?m)^[ \t]*checks='(\[.*\])'[ \t]*$", source)
if len(defaults) != 1:
    raise SystemExit("expected exactly one default nightly checks assignment")
checks = json.loads(defaults[0])
if not isinstance(checks, list) or not all(isinstance(c, str) for c in checks):
    raise SystemExit("invalid default nightly check list")
if len(checks) != len(set(checks)):
    raise SystemExit("duplicate default nightly checks")
if not heavy or set(checks) != heavy:
    raise SystemExit(
        f"nightly matrix drift: missing={sorted(heavy - set(checks))!r}, "
        f"unexpected={sorted(set(checks) - heavy)!r}"
    )
stale = heavy - set(flake.splitlines())
if stale:
    raise SystemExit(f"nightly checks missing from the flake: {sorted(stale)!r}")
print(f"Heavy check coverage OK ({len(heavy)} checks): {', '.join(sorted(heavy))}")
PY
fi

count="$(printf '%s' "$listed" | grep -c '' || true)"
echo "id PR check list matches pkgs/id/flake.nix: $count checks, ${#excluded[@]} excluded (nightly/aggregate)."
