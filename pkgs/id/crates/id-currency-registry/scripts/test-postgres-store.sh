#!/usr/bin/env bash
# test-postgres-store.sh — run PostgresStore's tests (#10070 item 1)
# against a real Postgres.
#
# Starts a throwaway cluster in a mktemp dir owned by this script,
# points ID_CURRENCY_REGISTRY_PG at it, runs the ignored tests in
# tests/postgres_store.rs (each makes and migrates its own
# database), and tears the cluster down. Requires initdb/pg_ctl on
# PATH and a Rust toolchain. Extra arguments go to the test binary.
set -euo pipefail

CRATE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MANIFEST="$CRATE_DIR/../../Cargo.toml"

PGDATA="$(mktemp -d /tmp/id-currency-registry-store-pg.XXXXXX)"
PGPORT="${PGPORT:-55440}"
export PGDATA

cleanup() {
  pg_ctl -D "$PGDATA" -m immediate stop >/dev/null 2>&1 || true
  case "$PGDATA" in
  /tmp/id-currency-registry-store-pg.*) rm -rf "$PGDATA" ;;
  esac
}
trap cleanup EXIT

initdb -D "$PGDATA" --auth=trust >/dev/null
pg_ctl -D "$PGDATA" -o "-k $PGDATA -p $PGPORT -c listen_addresses=''" -l "$PGDATA/pg.log" -w start >/dev/null

ID_CURRENCY_REGISTRY_PG="host=$PGDATA port=$PGPORT user=$(id -un) dbname=postgres"
export ID_CURRENCY_REGISTRY_PG

cargo test --manifest-path "$MANIFEST" -p id-currency-registry --features postgres \
  --test postgres_store -- --ignored "$@"
