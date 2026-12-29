#!/usr/bin/env bash
# Safe deployment rehearsal: replace every external command that could
# touch a live service or require credentials, then install with an
# isolated HOME and assert the checkout/state layout.
set -euo pipefail
unset CLOUDFLARE_ACCOUNT_ID
# The temporary checkout and installer must not inherit a caller-selected
# repository, index, or config file; otherwise Git commands can escape the
# rehearsal tree or run caller hooks.
while IFS= read -r git_var; do unset "$git_var"; done < <(compgen -e | sed -n '/^GIT_/p')

PKG="$(cd "$(dirname "$0")/.." && pwd)"
TMP_ROOT="${TMPDIR:-${XDG_RUNTIME_DIR:-/tmp}}"
if [[ ! -d $TMP_ROOT || ! -w $TMP_ROOT ]]; then TMP_ROOT=/tmp; fi
TMP="$(mktemp -d "${TMP_ROOT%/}/pm-aggregator-install.XXXXXX")"
# The rehearsal uses a disposable package copy and a temporary Git
# repository. Its legacy-store fixture cannot write through a symlink into
# the real checkout or race with a live writer.
BIN="$TMP/bin"
HOME_TEST="$TMP/home"
STATE="$HOME_TEST/.local/state/pm-aggregator"
INSTALL_SRC="$HOME_TEST/git/code/pm-stack/aggregator"
LEGACY_REAL="$INSTALL_SRC/roadmap-annotations.json"
LOG="$TMP/commands.log"
REAL_CP="$(command -v cp)"
REAL_MV="$(command -v mv)"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT
fixture_git() {
  env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE -u GIT_COMMON_DIR \
    -u GIT_OBJECT_DIRECTORY -u GIT_ALTERNATE_OBJECT_DIRECTORIES \
    -u GIT_CONFIG_PARAMETERS GIT_CONFIG_COUNT=0 GIT_CONFIG_NOSYSTEM=1 \
    GIT_CONFIG_GLOBAL=/dev/null git -c core.hooksPath=/dev/null -C "$HOME_TEST/git/code" "$@"
}
mkdir -p "$BIN" "$HOME_TEST/pm-stack" "$STATE" "$(dirname "$INSTALL_SRC")" "$INSTALL_SRC"
for path in package.json bun.lock tsconfig.json install.sh src test scripts opencode-tools systemd; do
  [ ! -e "$PKG/$path" ] || cp -a "$PKG/$path" "$INSTALL_SRC/"
done
fixture_git init -q
fixture_git config user.name "Install Rehearsal"
fixture_git config user.email "install-rehearsal@example.invalid"
fixture_git config commit.gpgsign false
fixture_git add pm-stack/aggregator
fixture_git commit -qm "isolated install rehearsal fixture"
ln -s "$PKG/../systemd" "$HOME_TEST/git/code/pm-stack/systemd"
ln -s "$STATE" "$HOME_TEST/pm-stack/aggregator"
UNIT_DST="$HOME_TEST/.config/systemd/user/pm-aggregator.service"
STORE_UNIT="$TMP/nix/store/home-manager-files/.config/systemd/user/pm-aggregator.service"
TEST_CLOUDFLARE_ACCOUNT_ID="0123456789abcdef0123456789abcdef"
TEST_D1_DATABASE_ID="57d15925-b0b8-4466-a92c-c200a6af4c45"
TEST_D1_DATABASE_ID_CHANGED="e3cf5078-1639-4c15-b078-378f0dc15621"
export TEST_CLOUDFLARE_ACCOUNT_ID
D1_GATEWAY_CONFIG="$HOME_TEST/git/code/pkgs/d1-gateway/worker/cloudflare.config.ts"
mkdir -p "$(dirname "$D1_GATEWAY_CONFIG")"
cat >"$D1_GATEWAY_CONFIG" <<TS
// Deliberately compacted to prove selection is by the fleet-platform
// binding rather than the last database ID on a matching line.
export default { worker: { env: { DB_FLEET_PLATFORM: bindings.d1({ name: "fleet-platform", id: "$TEST_D1_DATABASE_ID" }), DB_OTHER: bindings.d1({ name: "other", id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa" }) } } };
TS
mkdir -p "$(dirname "$UNIT_DST")" "$(dirname "$STORE_UNIT")"
cp "$PKG/../systemd/pm-aggregator.service" "$STORE_UNIT"
printf '%s\n' '# preserved Home Manager unit' >>"$STORE_UNIT"
chmod 444 "$STORE_UNIT"
ln -s "$STORE_UNIT" "$UNIT_DST"
printf '{"kept":"existing feed"}\n' >"$STATE/fleet-feed.json"

cat >"$BIN/systemctl" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'systemctl %s\n' "$*" >>"$TEST_LOG"
if [[ " $* " == *" show-environment "* ]]; then
  printf 'CLOUDFLARE_ACCOUNT_ID=%s\n' "$TEST_CLOUDFLARE_ACCOUNT_ID"
  exit 0
fi
if [[ " $* " == *" is-active "* ]]; then
  if [[ " $* " == *" --quiet "* ]]; then exit 0; fi
  echo active
fi
STUB

cat >"$BIN/bun" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
case "${1:-}" in
  -e)
    cat >/dev/null
    printf '%s\n' "$TEST_LIVE_VERSION"
    ;;
  install)
    printf 'bun-install cwd=%s\n' "$PWD" >>"$TEST_LOG"
    ;;
  *) exit 0 ;;
esac
STUB

cat >"$BIN/curl" <<'STUB'
#!/usr/bin/env bash
printf '{"version":"%s","status":"ok"}\n' "$TEST_LIVE_VERSION"
STUB

cat >"$BIN/sops" <<'STUB'
#!/usr/bin/env bash
# Test-only stand-in; never reads a real secret file.
if [ "${TEST_SOPS_FAIL:-0}" = 1 ]; then exit 1; fi
printf 'test-only-placeholder\n'
STUB

cat >"$BIN/cp" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
dest="${@: -1}"
if [[ "$dest" == "${TEST_UNIT_DST:?}" ]]; then
  echo "unexpected attempt to copy over Home Manager unit symlink: $dest" >&2
  exit 1
fi
exec "${TEST_REAL_CP:?}" "$@"
STUB

cat >"$BIN/mv" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
dest="${@: -1}"
if [ "${TEST_MV_FAIL:-0}" = 1 ] && [[ "$dest" == *"git/code/pm-stack/aggregator/roadmap-annotations.json" ]]; then
  echo "injected mv failure for rollback" >&2
  exit 1
fi
exec "${TEST_REAL_MV:?}" "$@"
STUB

chmod +x "$BIN/systemctl" "$BIN/bun" "$BIN/curl" "$BIN/sops" "$BIN/cp" "$BIN/mv"
if TEST_LOG="$LOG" TEST_UNIT_DST="$UNIT_DST" TEST_REAL_CP="$REAL_CP" HOME="$HOME_TEST" PATH="$BIN:$PATH" \
  bash "$PKG/install.sh" >"$TMP/worktree-refused.out" 2>&1; then
  echo 'install unexpectedly accepted a non-primary checkout' >&2
  exit 1
fi
printf '%s\n' '{"kept":"legacy annotations"}' >"$INSTALL_SRC/roadmap-annotations.json"
TEST_LOG="$LOG" \
  TEST_UNIT_DST="$UNIT_DST" \
  TEST_REAL_CP="$REAL_CP" TEST_REAL_MV="$REAL_MV" \
  TEST_LIVE_VERSION="$(fixture_git rev-parse HEAD)" \
  HOME="$HOME_TEST" PATH="$BIN:$PATH" \
  bash "$INSTALL_SRC/install.sh" >"$TMP/install.out"
TEST_LOG="$LOG" \
  TEST_UNIT_DST="$UNIT_DST" \
  TEST_REAL_CP="$REAL_CP" TEST_REAL_MV="$REAL_MV" \
  TEST_LIVE_VERSION="$(fixture_git rev-parse HEAD)" \
  HOME="$HOME_TEST" PATH="$BIN:$PATH" \
  bash "$INSTALL_SRC/install.sh" >"$TMP/install-second.out"

test -f "$STATE/.env"
test "$(stat -c '%a' "$STATE")" = 700
test "$(stat -c '%a' "$STATE/.env")" = 600
test -d "$STATE/snapshots"
test -f "$STATE/.deploy-tree-hash"
grep -Fx "PM_AGG_FEED_FILE=$STATE/fleet-feed.json" "$STATE/.env" >/dev/null
grep -Fx "PM_AGG_COMMENTS_FILE=$STATE/comments.json" "$STATE/.env" >/dev/null
grep -Fx "PM_AGG_ACTIONS_FILE=$STATE/actions.json" "$STATE/.env" >/dev/null
grep -Fx "PM_AGG_REGISTRY_FILE=$STATE/registry.json" "$STATE/.env" >/dev/null
grep -Fx "PM_AGG_SNAPSHOTS_DIR=$STATE/snapshots" "$STATE/.env" >/dev/null
grep -Fx "PM_AGG_QUOTA_CURRENT_FILE=$STATE/quota-current.json" "$STATE/.env" >/dev/null
grep -Fx "PM_AGG_COVERAGE_SNAPSHOT_FILE=$STATE/coverage-snapshot.json" "$STATE/.env" >/dev/null
grep -Fx "PM_AGG_ROADMAP_ANNOTATIONS_FILE=$STATE/roadmap-annotations.json" "$STATE/.env" >/dev/null
grep -Fx "CLOUDFLARE_ACCOUNT_ID=$TEST_CLOUDFLARE_ACCOUNT_ID" "$STATE/.env" >/dev/null
# CF-5e (#15561): the rendered env flips the push registry to the D1
# fleet-platform copy; Turso stays the rollback (unset the variable).
grep -Fx "PM_PUSH_REGISTRY_BACKEND=d1" "$STATE/.env" >/dev/null
# The D1 client also needs the fleet-platform database id; its canonical
# source is the d1-gateway binding, shared by local D1 API clients.
grep -Fx "PM_AGG_D1_DATABASE_ID=$TEST_D1_DATABASE_ID" "$STATE/.env" >/dev/null

# The legacy checkout store is migrated, not orphaned (#8763).
grep -Fx '{"kept":"legacy annotations"}' "$STATE/roadmap-annotations.json" >/dev/null
test ! -e "$INSTALL_SRC/roadmap-annotations.json"

grep -Fx 'WorkingDirectory=%h/git/code/pm-stack/aggregator' \
  "$HOME_TEST/.config/systemd/user/pm-aggregator.service" >/dev/null
grep -Fx 'EnvironmentFile=%h/.local/state/pm-aggregator/.env' \
  "$UNIT_DST" >/dev/null
grep -Fx '# preserved Home Manager unit' "$UNIT_DST" >/dev/null
test -L "$UNIT_DST"
test "$(readlink "$UNIT_DST")" = "$STORE_UNIT"
grep -Fx 'WorkingDirectory=%h/git/code/pm-stack/aggregator' \
  "$HOME_TEST/.config/systemd/user/quota-gatherer.service" >/dev/null
grep -Fx 'Environment=QUOTA_CURRENT_PATH=%h/.local/state/pm-aggregator/quota-current.json' \
  "$HOME_TEST/.config/systemd/user/quota-gatherer.service" >/dev/null
test ! -e "$HOME_TEST/.config/systemd/user/quota-gatherer.timer"
! grep -F 'systemctl --user enable --now quota-gatherer.timer' "$LOG" >/dev/null
grep -F 'systemctl --user stop quota-gatherer.timer' "$LOG" >/dev/null
RETIRE_LINE="$(grep -n -F 'systemctl --user stop quota-gatherer.timer' "$LOG" | head -n 1 | cut -d: -f1)"
RESTART_LINE="$(grep -n -F 'systemctl --user restart pm-aggregator.service' "$LOG" | head -n 1 | cut -d: -f1)"
test -n "$RETIRE_LINE" && test -n "$RESTART_LINE" && test "$RETIRE_LINE" -lt "$RESTART_LINE"

# The old feed bridge survives; the package itself is no longer copied
# into the state directory.
test -L "$HOME_TEST/pm-stack/aggregator"
test "$(readlink "$HOME_TEST/pm-stack/aggregator")" = "$STATE"
test ! -e "$STATE/src"
grep -Fx '{"kept":"existing feed"}' "$STATE/fleet-feed.json" >/dev/null
test "$(grep -c -Fx "bun-install cwd=$INSTALL_SRC" "$LOG")" = 1
test "$(grep -c -F 'systemctl --user restart pm-aggregator.service' "$LOG")" = 1
grep -F 'DEST_DIR="~/.local/state/pm-aggregator"' "$PKG/scripts/push-fleet-feed.sh" >/dev/null

# Failure recovery (CodeRabbit on PR #8765): with the annotations
# destination already populated, a changed-inputs install must stop
# the writer before the both-exist warning too, and a sops failure
# after that stop must restart the service on the previous
# configuration -- never leave it stopped with a half-rendered env.
printf '%s\n' '{"kept":"legacy annotations"}' >"$INSTALL_SRC/roadmap-annotations.json"
mkdir -p "$HOME_TEST/secrets"
printf 'dummy: not-a-real-secret\n' >"$HOME_TEST/secrets/pm-stack.sops.yaml"
if TEST_LOG="$LOG" TEST_UNIT_DST="$UNIT_DST" TEST_REAL_CP="$REAL_CP" TEST_REAL_MV="$REAL_MV" TEST_SOPS_FAIL=1 TEST_LIVE_VERSION="$(fixture_git rev-parse HEAD)" HOME="$HOME_TEST" PATH="$BIN:$PATH" bash "$INSTALL_SRC/install.sh" >"$TMP/install-failed.out" 2>&1; then
  echo 'install unexpectedly succeeded with a failing sops' >&2
  exit 1
fi
test "$(grep -c -F 'systemctl --user stop pm-aggregator.service' "$LOG")" = 2
test "$(grep -c -F 'systemctl --user start pm-aggregator.service' "$LOG")" = 1
test "$(grep -c -Fx 'systemctl --user restart pm-aggregator.service' "$LOG")" = 1
grep -Fx '{"kept":"legacy annotations"}' "$INSTALL_SRC/roadmap-annotations.json" >/dev/null
grep -Fx '{"kept":"legacy annotations"}' "$STATE/roadmap-annotations.json" >/dev/null
test ! -e "$STATE/.env.tmp"
grep -Fx "PM_AGG_ROADMAP_ANNOTATIONS_FILE=$STATE/roadmap-annotations.json" "$STATE/.env" >/dev/null

# Failed-rollback coverage (CodeRabbit on PR #8765): the migration
# succeeds, the env render fails, and the rollback move itself fails.
# The service must be left stopped -- starting it would point the
# previous configuration at a missing store -- the failure must be
# reported, and the migrated store stays in the state directory.
printf '%s\n' '{"kept":"legacy annotations"}' >"$INSTALL_SRC/roadmap-annotations.json"
mv "$STATE/roadmap-annotations.json" "$TMP/state-annotations-aside.json"
printf 'dummy: changed-again\n' >"$HOME_TEST/secrets/pm-stack.sops.yaml"
if TEST_LOG="$LOG" TEST_UNIT_DST="$UNIT_DST" TEST_REAL_CP="$REAL_CP" TEST_REAL_MV="$REAL_MV" TEST_MV_FAIL=1 TEST_SOPS_FAIL=1 TEST_LIVE_VERSION="$(fixture_git rev-parse HEAD)" HOME="$HOME_TEST" PATH="$BIN:$PATH" bash "$INSTALL_SRC/install.sh" >"$TMP/install-rollback-failed.out" 2>&1; then
  echo 'install unexpectedly succeeded with failing sops and mv' >&2
  exit 1
fi
grep -F 'could not move the migrated roadmap annotations' "$TMP/install-rollback-failed.out" >/dev/null
test "$(grep -c -F 'systemctl --user start pm-aggregator.service' "$LOG")" = 1
grep -Fx '{"kept":"legacy annotations"}' "$STATE/roadmap-annotations.json" >/dev/null
test ! -e "$INSTALL_SRC/roadmap-annotations.json"
test ! -e "$STATE/.env.tmp"

# Restore the initial absent-SOPS state before isolating the two D1
# deployment-input changes; otherwise the earlier failure fixtures would
# also change the hash and obscure what caused the rerender.
rm -f "$HOME_TEST/secrets/pm-stack.sops.yaml"
# Deployment input changes must re-render and restart even when package
# source is unchanged: first the account only, then the D1 target only.
TEST_CLOUDFLARE_ACCOUNT_ID="fedcba9876543210fedcba9876543210"
export TEST_CLOUDFLARE_ACCOUNT_ID
TEST_LOG="$LOG" TEST_UNIT_DST="$UNIT_DST" TEST_REAL_CP="$REAL_CP" TEST_REAL_MV="$REAL_MV" \
  TEST_LIVE_VERSION="$(fixture_git rev-parse HEAD)" HOME="$HOME_TEST" PATH="$BIN:$PATH" \
  bash "$INSTALL_SRC/install.sh" >"$TMP/install-account-change.out"
grep -Fx "CLOUDFLARE_ACCOUNT_ID=$TEST_CLOUDFLARE_ACCOUNT_ID" "$STATE/.env" >/dev/null
test "$(grep -c -F 'systemctl --user restart pm-aggregator.service' "$LOG")" = 2

cat >"$D1_GATEWAY_CONFIG" <<TS
// Deliberately compacted to prove selection is by the fleet-platform
// binding rather than the last database ID on a matching line.
export default { worker: { env: { DB_FLEET_PLATFORM: bindings.d1({ name: "fleet-platform", id: "$TEST_D1_DATABASE_ID_CHANGED" }), DB_OTHER: bindings.d1({ name: "other", id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa" }) } } };
TS
TEST_LOG="$LOG" TEST_UNIT_DST="$UNIT_DST" TEST_REAL_CP="$REAL_CP" TEST_REAL_MV="$REAL_MV" \
  TEST_LIVE_VERSION="$(fixture_git rev-parse HEAD)" HOME="$HOME_TEST" PATH="$BIN:$PATH" \
  bash "$INSTALL_SRC/install.sh" >"$TMP/install-d1-change.out"
grep -Fx "PM_AGG_D1_DATABASE_ID=$TEST_D1_DATABASE_ID_CHANGED" "$STATE/.env" >/dev/null
test "$(grep -c -F 'systemctl --user restart pm-aggregator.service' "$LOG")" = 3

echo 'install rehearsal passed (isolated HOME; no live service or credentials used)'
