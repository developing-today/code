#!/usr/bin/env bash
# Verification for issue #24378 (claimant migration-0028):
# apply the pkgs/fleet migration chain, then the claimant migrations
# 0021-0028, to a clean-room Postgres; run the migration-0028
# synthetic test; then two-session contended-row checks for both
# fail_repo_task and bind_repo_task_lane_session.
# Run from the repo root of the PR branch checkout.
set -u
FLEET_DIR="$PWD/pkgs/fleet/migrations"
CLAIM_DIR="$PWD/pm-stack/opencode-claimant"
[ -d "$FLEET_DIR" ] || { echo "BOOTSTRAP FAIL: no pkgs/fleet/migrations"; exit 3; }
[ -f "$CLAIM_DIR/migration-0028.sql" ] || { echo "BOOTSTRAP FAIL: no migration-0028.sql"; exit 3; }

# --- obtain postgres binaries -------------------------------------------
if ! command -v initdb >/dev/null 2>&1; then
  if command -v docker >/dev/null 2>&1; then
    echo "BOOTSTRAP: docker postgres"
    docker run -d --name pg24378 -e POSTGRES_PASSWORD=pw -e POSTGRES_DB=fleettest -p 54398:5432 postgres:16 >/dev/null
    for i in $(seq 1 30); do docker exec pg24378 pg_isready -U postgres >/dev/null 2>&1 && break; sleep 2; done
    PSQL="docker exec -i pg24378 psql -U postgres -d fleettest -v ON_ERROR_STOP=1"
    PSQLA="docker exec -i pg24378 psql -U postgres -d fleettest"
  else
    echo "BOOTSTRAP: nix postgresql_16"
    # postgresql_16 has multiple outputs; pick the one carrying bin/initdb
    PGBIN=""
    for p in $(nix --extra-experimental-features 'nix-command flakes' build --no-link --print-out-paths nixpkgs#postgresql_16); do
      if [ -x "$p/bin/initdb" ]; then PGBIN=$p; break; fi
    done
    [ -n "$PGBIN" ] || { echo "BOOTSTRAP FAIL: no initdb in nix outputs"; exit 3; }
    export PATH="$PGBIN/bin:$PATH"
  fi
fi
if [ -z "${PSQL:-}" ]; then
  export PGDATA=/tmp/pg24378-data PGHOST=/tmp PGPORT=54398 PGUSER=postgres
  rm -rf "$PGDATA"
  # initdb/postgres refuse to run as root: drop to an unprivileged user
  RUNAS=""
  if [ "$(id -u)" = "0" ]; then
    if id pgverify >/dev/null 2>&1; then RUNAS=pgverify
    elif id vscode >/dev/null 2>&1; then RUNAS=vscode
    else useradd -m pgverify && RUNAS=pgverify; fi
    echo "Running postgres as user: $RUNAS"
  fi
  if [ -n "$RUNAS" ]; then
    runuser -u "$RUNAS" -- env PATH="$PATH" PGDATA="$PGDATA" bash -c \
      'initdb -D "$PGDATA" -U postgres --auth-local=trust --auth-host=trust >/dev/null && pg_ctl -D "$PGDATA" -o "-k /tmp -p 54398" -l /tmp/pg24378.log start' || exit 3
  else
    initdb -D "$PGDATA" -U postgres --auth-local=trust >/dev/null || exit 3
    pg_ctl -D "$PGDATA" -o "-k /tmp -p 54398" -l /tmp/pg24378.log start || exit 3
  fi
  createdb fleettest
  PSQL="psql -d fleettest -v ON_ERROR_STOP=1"
  PSQLA="psql -d fleettest"
fi
echo "PSQL route: $PSQL"

# roles the migrations grant to (Supabase-style roles, absent in clean room)
$PSQLA -c "do \$\$ begin
  if not exists (select 1 from pg_roles where rolname='service_role') then create role service_role nologin; end if;
  if not exists (select 1 from pg_roles where rolname='authenticated') then create role authenticated nologin; end if;
  if not exists (select 1 from pg_roles where rolname='anon') then create role anon nologin; end if;
end \$\$;" || exit 3

# --- apply pkgs/fleet chain in lexical order ------------------------------
FAILURES=""
for f in $(ls "$FLEET_DIR"/*.sql | grep -v '_test\.sql$' | grep -v '_rollback\.sql$' | grep -v '\.check\.sql$' | sort); do
  b=$(basename "$f")
  if $PSQL -q -f "$f" >/tmp/apply-fleet-$b.log 2>&1; then
    echo "APPLY OK   fleet/$b"
  else
    echo "APPLY FAIL fleet/$b (see apply log tail)"; tail -3 /tmp/apply-fleet-$b.log
    FAILURES="$FAILURES fleet/$b"
  fi
done
# --- apply claimant migrations 0021-0028 ----------------------------------
for f in $(ls "$CLAIM_DIR"/migration-*.sql | grep -v '_test\.sql$' | sort); do
  b=$(basename "$f")
  if $PSQL -q -f "$f" >/tmp/apply-claimant-$b.log 2>&1; then
    echo "APPLY OK   claimant/$b"
  else
    echo "APPLY FAIL claimant/$b (see apply log tail)"; tail -3 /tmp/apply-claimant-$b.log
    FAILURES="$FAILURES claimant/$b"
  fi
done
echo "CHAIN FAILURES:${FAILURES:- none}"
case "$FAILURES" in
  *fleet/0001_agent.sql*|*claimant/*)
    echo "RESULT: FAIL — a prerequisite or a claimant migration did not apply"; exit 1;;
esac

# --- synthetic test ---------------------------------------------------------
if $PSQL -f "$CLAIM_DIR/migration-0028_test.sql" >/tmp/test24378.log 2>&1; then
  echo "TEST 0028: PASS"
else
  echo "TEST 0028: FAIL"; cat /tmp/test24378.log; echo "RESULT: FAIL"; exit 1
fi

# --- two-session contended-row checks ---------------------------------------
# After the test file, the synthetic task is CLAIMED by test-worker-24378.
TASK_ID=$($PSQLA -t -A -c "select id from agent.tasks where dedupe_key='repo-health:v1:test:claimant-lock-timeout:24378'")
echo "Contended task id: $TASK_ID"
[ -n "$TASK_ID" ] || { echo "CONTENTION: FAIL (no synthetic task)"; echo "RESULT: FAIL"; exit 1; }

check_contention() {
  local label="$1" call="$2"
  ( $PSQLA -c "begin; select id from agent.tasks where id=$TASK_ID for update; select pg_sleep(25); commit;" >/tmp/sessionA-$label.log 2>&1 ) &
  sleep 3
  local start end bout brc elapsed
  start=$(date +%s)
  bout=$($PSQLA -c "$call" 2>&1); brc=$?
  end=$(date +%s); elapsed=$((end-start))
  echo "[$label] Session B rc=$brc elapsed=${elapsed}s output: $bout"
  wait
  if [ $brc -ne 0 ] && echo "$bout" | grep -q "locked by another transaction" && [ $elapsed -lt 20 ]; then
    echo "CONTENTION $label: PASS (bounded wait, distinct contention error)"
    return 0
  fi
  echo "CONTENTION $label: FAIL"
  return 1
}

check_contention fail "select agent.fail_repo_task($TASK_ID, 'test-worker-24378', 'contended fail (#24378)', 'transient')" || { echo "RESULT: FAIL"; exit 1; }

# bind contention: ensure a ledger row exists and is unbound, task still claimed
$PSQLA -c "select agent.assign_repo_task_lane($TASK_ID, 'test-worker-24378')" >/dev/null 2>&1
check_contention bind "select agent.bind_repo_task_lane_session($TASK_ID, 'test-worker-24378', 'test-session-24378')" || { echo "RESULT: FAIL"; exit 1; }

echo "RESULT: PASS"
