#!/usr/bin/env bash
# test-postgres-store.sh — run PostgresStore's tests (#10070 item 1)
# against a real Postgres.
#
# Starts a throwaway cluster in a mktemp dir owned by this script,
# points ID_CURRENCY_REGISTRY_PG at it, runs the ignored tests in
# tests/postgres_store.rs (each makes and migrates its own
# database), and tears the cluster down. Requires initdb/pg_ctl on
# PATH and a Rust toolchain. Extra arguments go to the test binary.
#
# Postgres refuses to run as root, so under root (a CI container) the
# cluster runs as an unprivileged PG_TEST_USER (default
# id-registry-pg), created if missing; the tests still run as root
# and connect over the cluster's socket as that role.
set -euo pipefail

CRATE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MANIFEST="$CRATE_DIR/../../Cargo.toml"

PGDATA="$(mktemp -d /tmp/id-currency-registry-store-pg.XXXXXX)"
PGPORT="${PGPORT:-55440}"
export PGDATA

PG_ROLE="$(id -un)"
as_pg() { "$@"; }
if [ "$(id -u)" = 0 ]; then
  PG_ROLE="${PG_TEST_USER:-id-registry-pg}"
  id -u "$PG_ROLE" >/dev/null 2>&1 || useradd --system --no-create-home "$PG_ROLE"
  chown "$PG_ROLE" "$PGDATA"
  as_pg() { runuser -u "$PG_ROLE" -- "$@"; }
fi

cleanup() {
  as_pg pg_ctl -D "$PGDATA" -m immediate stop >/dev/null 2>&1 || true
  case "$PGDATA" in
  /tmp/id-currency-registry-store-pg.*) rm -rf "$PGDATA" ;;
  esac
}
trap cleanup EXIT

as_pg initdb -D "$PGDATA" --auth=trust >/dev/null
as_pg pg_ctl -D "$PGDATA" -o "-k $PGDATA -p $PGPORT -c listen_addresses=''" -l "$PGDATA/pg.log" -w start >/dev/null

ID_CURRENCY_REGISTRY_PG="host=$PGDATA port=$PGPORT user=$PG_ROLE dbname=postgres"
export ID_CURRENCY_REGISTRY_PG

cargo test --manifest-path "$MANIFEST" -p id-currency-registry --features postgres \
  --test postgres_store -- --ignored "$@"
