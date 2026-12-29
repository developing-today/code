#!/bin/sh
# Read inputs next to the test's symlink; this executable itself is immutable.
[ "$#" -eq 1 ] && [ "$1" = version ] || exit 2
dir=${0%/*}
IFS= read -r status < "$dir/exit-status" || exit 2
cat "$dir/version-output" || exit 2
exit "$status"
