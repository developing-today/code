#!/usr/bin/env bash
set -euo pipefail

script="$(cd -- "$(dirname -- "$0")" && pwd)/repo-archive-backup.sh"
sandbox="$(mktemp -d)"
trap 'rm -rf -- "$sandbox"' EXIT
export HOME="$sandbox/home"
export PATH="$sandbox/bin:$PATH"
export TRACE="$sandbox/trace"
mkdir -p "$HOME/repo-archive" "$HOME/backups/restic" "$sandbox/bin"

cat >"$sandbox/bin/fleet" <<'MOCK'
#!/usr/bin/env bash
[[ "$*" == 'secrets get --upstream restic.repo-archive-password' ]] || exit 77
printf test-password
MOCK
cat >"$sandbox/bin/restic" <<'MOCK'
#!/usr/bin/env bash
set -eu
[[ "$RESTIC_PASSWORD" == test-password ]]
if [[ "$1" == --no-lock ]]; then shift; fi
[[ "$1" == -r ]]
if [[ "$2" == 'rclone:backupdrive:existing' ]]; then
  leg=drive
elif [[ "$2" == "$HOME/backups/restic/repo-archive" ]]; then
  leg=local
else
  exit 71
fi
cmd="$3"
shift 3
printf '%s %s\n' "$leg" "$cmd" >>"$TRACE"
case "$cmd" in
  cat) [[ "$*" == config ]] ;;
  backup) [[ "$*" == "$HOME/repo-archive --tag repo-archive-daily" ]] ;;
  check) [[ "$#" -eq 0 ]] ;;
  forget) [[ "$*" == '--tag repo-archive-daily --keep-last 7 --keep-daily 7 --keep-weekly 4 --prune' ]] ;;
  *) exit 72 ;;
esac
[[ "$leg $cmd" != "${FAIL:-}" ]]
MOCK
printf '#!/usr/bin/env bash\nexit 73\n' >"$sandbox/bin/rclone"
chmod +x "$sandbox/bin/"*
export REPO_ARCHIVE_DRIVE_REPO=rclone:backupdrive:existing
marker="$HOME/backups/restic/.last-success-epoch"

expect_failure() {
  if bash "$script" >"$sandbox/log" 2>&1; then
    cat "$sandbox/log" >&2
    return 1
  fi
  grep -Fq FAILED "$sandbox/log"
  [[ "$(cat "$marker")" == 42 ]]
}
assert_trace() {
  diff -u <(printf '%s\n' "$@") "$TRACE"
}
printf '42\n' >"$marker"
: >"$TRACE"
REPO_ARCHIVE_DRIVE_REPO=rclone:wrong:existing expect_failure
[[ ! -s $TRACE ]]
FAIL='drive cat' expect_failure
assert_trace 'local cat' 'drive cat'

: >"$TRACE"
FAIL='drive check' REPO_ARCHIVE_APPLY_RETENTION=1 expect_failure
assert_trace 'local cat' 'drive cat' 'local backup' 'local check' 'drive backup' 'drive check'

: >"$TRACE"
bash "$script" >"$sandbox/log"
assert_trace 'local cat' 'drive cat' 'local backup' 'local check' 'drive backup' 'drive check'
grep -Eq '^[1-9][0-9]{9}$' "$marker"
grep -Fq 'OK local + dedicated backup Drive' "$sandbox/log"

: >"$TRACE"
REPO_ARCHIVE_APPLY_RETENTION=1 bash "$script"
assert_trace 'local cat' 'drive cat' 'local backup' 'local check' 'drive backup' 'drive check' 'local forget' 'drive forget'

: >"$TRACE"
(
  flock 9
  bash "$script" | grep -Fq SKIP
) 9>"$HOME/backups/restic/.repo-archive-backup.lock"
[[ ! -s $TRACE ]]
echo REPO_ARCHIVE_DRIVE_MIGRATION_OK
