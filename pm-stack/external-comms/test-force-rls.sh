#!/usr/bin/env bash
set -euo pipefail

if (($#)); then
  echo "usage: $0" >&2
  exit 2
fi

comms_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
base="$comms_dir/migration-0001-agent-external-comms.sql"
up="$comms_dir/migration-0003-agent-external-comms-force-rls.sql"
down="$comms_dir/migration-0003-agent-external-comms-force-rls.down.sql"
container="external-comms-force-rls-test-$$"

if ! command -v docker >/dev/null 2>&1; then
  echo "docker is required for the disposable PostgreSQL migration test" >&2
  exit 1
fi
if docker container inspect "$container" >/dev/null 2>&1; then
  echo "refusing to reuse existing container: $container" >&2
  exit 1
fi

cleanup() {
  docker rm -f "$container" >/dev/null 2>&1 || true
}
trap cleanup EXIT

docker run --detach --rm \
  --name "$container" \
  --env POSTGRES_HOST_AUTH_METHOD=trust \
  --env POSTGRES_DB=external_comms_test \
  postgres:16-alpine >/dev/null

ready=false
for _ in $(seq 1 60); do
  if docker exec "$container" psql -X -qAt -U postgres -d external_comms_test -c 'SELECT 1' >/dev/null 2>&1; then
    ready=true
    break
  fi
  sleep 1
done
if [[ $ready != true ]]; then
  echo "disposable PostgreSQL did not become ready" >&2
  exit 1
fi

psql_test() {
  docker exec -i "$container" psql -X -v ON_ERROR_STOP=1 -U postgres -d external_comms_test "$@"
}

psql_test -c 'CREATE ROLE service_role BYPASSRLS LOGIN; CREATE SCHEMA agent;'
psql_test <"$base"
psql_test -c 'CREATE ROLE external_comms_owner LOGIN NOSUPERUSER NOBYPASSRLS; ALTER TABLE agent.external_comms OWNER TO external_comms_owner;'

# A table owner that cannot bypass RLS would lose access after FORCE, so the
# migration must refuse before changing relforcerowsecurity.
if psql_test <"$up" >/dev/null 2>&1; then
  echo "force-RLS migration should refuse an owner without BYPASSRLS" >&2
  exit 1
fi
state="$(psql_test -Atc "SELECT relrowsecurity::text || ':' || relforcerowsecurity::text FROM pg_class WHERE oid = 'agent.external_comms'::regclass")"
if [[ $state != "true:false" ]]; then
  echo "unsafe-owner refusal changed the table's RLS state: $state" >&2
  exit 1
fi

psql_test -c 'ALTER TABLE agent.external_comms OWNER TO postgres; DROP ROLE external_comms_owner;'
psql_test <"$up"
state="$(psql_test -Atc "SELECT relrowsecurity::text || ':' || relforcerowsecurity::text FROM pg_class WHERE oid = 'agent.external_comms'::regclass")"
if [[ $state != "true:true" ]]; then
  echo "expected FORCE RLS while preserving RLS enablement: $state" >&2
  exit 1
fi

after_force="$(psql_test -Atc "INSERT INTO agent.external_comms (id, sent_at, identity, channel, destination, kind, approval_basis, summary) VALUES ('force-check', now(), 'fleet:test', 'github', 'o/r', 'issue', 'per-item approval', 'owner path remains available') RETURNING id")"
if [[ $after_force != "force-check" ]]; then
  echo "table owner could not write after FORCE RLS: $after_force" >&2
  exit 1
fi

psql_test <"$down"
state="$(psql_test -Atc "SELECT relrowsecurity::text || ':' || relforcerowsecurity::text FROM pg_class WHERE oid = 'agent.external_comms'::regclass")"
if [[ $state != "true:false" ]]; then
  echo "down migration did not restore owner bypass without disabling RLS: $state" >&2
  exit 1
fi
rows="$(psql_test -Atc "SELECT count(*) FROM agent.external_comms WHERE id = 'force-check'")"
if [[ $rows != "1" ]]; then
  echo "down migration changed external-comms data: $rows rows remain" >&2
  exit 1
fi

echo "ok - external-comms FORCE RLS preflight, application, owner write and rollback"
