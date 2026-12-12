#!/usr/bin/env bash
# Named oracle: --plan for id-tui-shell/linux-x86_64 must print its
# manifest version, granular tag, and asset base exactly; Android remains
# unsupported, and unknown or extra arguments must be usage errors.
# Command line: no flags or positionals; parse before invoking any command.
set -euo pipefail

if (($# != 0)); then
  echo "usage: id-shell-release.test.sh" >&2
  exit 2
fi

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
release="$root/.github/scripts/id-shell-release.sh"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/pkgs/id/crates/id-tui-shell/Cargo.toml" | head -n 1)
[[ -n $version ]] || {
  echo "id-shell-release.test.sh: TUI manifest has no version" >&2
  exit 1
}
expected=$(printf 'app=id-tui-shell\nplatform=linux-x86_64\nversion=%s\ntag=id-tui-shell/linux-x86_64/v%s\nasset_base=id-tui-shell-linux-x86_64-v%s\n' \
  "$version" "$version" "$version")
actual=$(bash "$release" --plan id-tui-shell linux-x86_64)
if [[ $actual != "$expected" ]]; then
  printf 'expected plan:\n%s\nactual plan:\n%s\n' "$expected" "$actual" >&2
  exit 1
fi

if output=$(bash "$release" --plan id-tui-shell android 2>&1); then
  echo "unsupported TUI Android pair unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'unsupported app/platform: id-tui-shell/android' <<<"$output"

if output=$(bash "$release" --plan id-tui-shell linux-x86_64 extra 2>&1); then
  echo "extra argument unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'usage:' <<<"$output"

if output=$(bash "$release" --bogus id-tui-shell linux-x86_64 2>&1); then
  echo "unknown option unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'unknown argument --bogus' <<<"$output"

# OUTDIR that exists as a file refuses before any gate subprocess (#23766).
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf 'occupied\n' >"$tmp/outfile"
if output=$(bash "$release" id-tui-shell linux-x86_64 "$tmp/outfile" 2>&1); then
  echo "file OUTDIR unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'OUTDIR exists and is not a directory' <<<"$output"
if grep -Fq -- '--- gate' <<<"$output"; then
  echo "file OUTDIR reached the gate subprocess" >&2
  exit 1
fi
mkfifo "$tmp/outfifo"
if output=$(bash "$release" id-tui-shell linux-x86_64 "$tmp/outfifo" 2>&1); then
  echo "FIFO OUTDIR unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'OUTDIR exists and is not a directory' <<<"$output"

# Traversal GRADLE_VERSION refuses before use in paths/URL (#23766).
if output=$(GRADLE_VERSION='../../etc' bash "$release" --plan id-android-shell android 2>&1); then
  echo "traversal GRADLE_VERSION unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'GRADLE_VERSION must be a dotted numeric version' <<<"$output"

echo "id-shell-release plan oracle passed"
