#!/usr/bin/env bash
# Test contract: accepts no arguments; runs the Fleet runtime-role migration
# and check against an isolated PostgreSQL 16 container, then removes it.
set -euo pipefail

if (($# != 0)); then
  printf 'usage: %s\n' "$0" >&2
  exit 2
fi

if ! command -v docker >/dev/null 2>&1; then
  printf 'docker is required\n' >&2
  exit 1
fi

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
container_name="fleet-runtime-role-test-$$"
cleanup() {
  docker rm -f "$container_name" >/dev/null 2>&1 || true
}
trap cleanup EXIT

docker run --rm --name "$container_name" -e POSTGRES_PASSWORD=test -d postgres:16-alpine >/dev/null

ready=false
for _ in {1..30}; do
  if docker exec "$container_name" pg_isready -U postgres -d postgres >/dev/null 2>&1; then
    ready=true
    break
  fi
  sleep 1
done
if [[ $ready != true ]]; then
  printf 'temporary PostgreSQL did not become ready\n' >&2
  exit 1
fi

docker exec -i "$container_name" psql -X -v ON_ERROR_STOP=1 -U postgres -d postgres <<'SQL'
CREATE ROLE authenticator NOLOGIN NOINHERIT;
CREATE SCHEMA agent;
CREATE TABLE agent.tasks (id bigint PRIMARY KEY);
ALTER TABLE agent.tasks ENABLE ROW LEVEL SECURITY;
SQL

docker exec -i "$container_name" psql -X -v ON_ERROR_STOP=1 -U postgres -d postgres <"$script_dir/0029_fleet_runtime_role.sql"
docker exec -i "$container_name" psql -X -v ON_ERROR_STOP=1 -U postgres -d postgres <"$script_dir/0029_fleet_runtime_role.check.sql"
