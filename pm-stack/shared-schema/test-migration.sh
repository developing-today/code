#!/usr/bin/env bash
set -euo pipefail

schema_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
migrations="$schema_dir/migrations"
up="$migrations/20261105_0001_action_event_store.up.sql"
down="$migrations/20261105_0001_action_event_store.down.sql"
orch_up="$migrations/20261111_0001_orchestration_state.up.sql"
orch_down="$migrations/20261111_0001_orchestration_state.down.sql"
up2="$migrations/20261116_0001_aggregator_remote_stores.up.sql"
down2="$migrations/20261116_0001_aggregator_remote_stores.down.sql"
up3="$migrations/20261122_0001_shared_comments.up.sql"
down3="$migrations/20261122_0001_shared_comments.down.sql"
up4="$migrations/20261129_0001_roadmap_annotations.up.sql"
down4="$migrations/20261129_0001_roadmap_annotations.down.sql"
up5="$migrations/20261129_0002_agg_views.up.sql"
down5="$migrations/20261129_0002_agg_views.down.sql"
up6="$migrations/20261129_0003_agg_alerts.up.sql"
down6="$migrations/20261129_0003_agg_alerts.down.sql"
up7="$migrations/20261129_0004_shared_items_links.up.sql"
down7="$migrations/20261129_0004_shared_items_links.down.sql"
up8="$migrations/20261129_0005_agg_quota_current.up.sql"
down8="$migrations/20261129_0005_agg_quota_current.down.sql"
up9="$migrations/20261129_0006_agg_coverage.up.sql"
down9="$migrations/20261129_0006_agg_coverage.down.sql"
up10="$migrations/20261129_0007_agg_feed.up.sql"
down10="$migrations/20261129_0007_agg_feed.down.sql"
up11="$migrations/20261129_0008_agg_identity_registry.up.sql"
down11="$migrations/20261129_0008_agg_identity_registry.down.sql"
orch_tier_up="$migrations/20261130_0001_orchestration_tier_needs_user.up.sql"
orch_tier_down="$migrations/20261130_0001_orchestration_tier_needs_user.down.sql"
up12="$migrations/20261213_0001_force_rls.up.sql"
down12="$migrations/20261213_0001_force_rls.down.sql"
container="pm-action-schema-test-$$"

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
  --env POSTGRES_DB=pm_actions_test \
  postgres:16-alpine >/dev/null

ready=false
for _ in $(seq 1 60); do
  if docker exec "$container" psql -X -qAt -U postgres -d pm_actions_test -c 'SELECT 1' >/dev/null 2>&1; then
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
  docker exec -i "$container" psql -X -v ON_ERROR_STOP=1 -U postgres -d pm_actions_test "$@"
}

# The migrations' service_role is a BYPASSRLS role (the hosted-Postgres
# convention the DDL was written for); model that so the test proves
# the role can actually operate under the RLS model, not just hold grants.
psql_test -c 'CREATE ROLE service_role BYPASSRLS LOGIN;'
psql_test <"$up"
# #5005: the orchestration state tables are part of the shared RLS
# surface, so build them before the later force-RLS migration.
psql_test <"$orch_up"
# #6815: the add-on stores depend on the action contract above, so the
# test applies them in the documented order and rolls them back in reverse.
psql_test <"$up2"
# #1744: shared_comments depends on no earlier table; it applies after
# the #6815 stores and rolls back before them (reverse order).
psql_test <"$up3"
# #1744: the roadmap-annotation tables depend on no earlier table; they
# apply after shared_comments and roll back before it (reverse order).
psql_test <"$up4"
# #1744: agg_views depends on no earlier table; it applies after the
# roadmap-annotation tables and rolls back before them (reverse order).
psql_test <"$up5"
# #1744: the agg_alerts_* tables depend on no earlier table; they
# apply after agg_views and roll back before it (reverse order).
psql_test <"$up6"
# #1744 Move 2: shared_items / shared_links depend on no earlier
# table (shared_links references shared_items inside the same
# migration); they apply after the alerts tables.
psql_test <"$up7"
# #1744 Move 1 step 3: the agg_quota_current_* tables depend on no
# earlier table (windows reference entries inside the same
# migration); they apply after shared_items / shared_links.
psql_test <"$up8"
# #1744 Move 1 step 3: the agg_coverage_* tables depend on no
# earlier table (repo rows reference reports inside the same
# migration); they apply after the quota-current tables.
psql_test <"$up9"
# #1744 Move 1 step 3: agg_feed_snapshots depends on no earlier
# table; it applies after the coverage tables.
psql_test <"$up10"
# #1744 Move 1 step 2: agg_identity_sessions depends on no earlier
# table; it applies after the coverage tables (and after the feed
# snapshots once 20261129_0007 lands).
psql_test <"$up11"
# #13507 A10: widen orch_items.tier before the force-RLS migration
# checks the final orchestration table shape.
psql_test <"$orch_tier_up"

# The force-RLS migration must refuse to change owner access when a target
# table is owned by a role without BYPASSRLS, and must force every shared
# schema table that already has RLS enabled.
psql_test -c 'CREATE ROLE rls_owner_nobypass LOGIN;'
psql_test -c 'ALTER TABLE public.agg_actions OWNER TO rls_owner_nobypass;'
if psql_test <"$up12" >/dev/null 2>&1; then
  echo "force-RLS migration should refuse a non-bypass table owner" >&2
  exit 1
fi
psql_test -c 'ALTER TABLE public.agg_actions OWNER TO postgres; DROP ROLE rls_owner_nobypass;'
psql_test <"$up12"
rls_force_state="$(psql_test -Atc "SELECT count(*) FILTER (WHERE NOT c.relforcerowsecurity)::text || ':' || count(*)::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = 'public' AND c.relrowsecurity")"
if [[ $rls_force_state != "0:23" ]]; then
  echo "expected all 23 RLS-enabled shared-schema tables forced: $rls_force_state" >&2
  exit 1
fi
echo "ok - all 23 shared-schema RLS tables are forced and unsafe owners are refused"

# A pre-token action is valid, as are modern actions and the source's JSON
# object payload/author contracts.
psql_test -c "INSERT INTO public.agg_actions
  (id, kind, verb, object_ref, payload, author, created_at)
  VALUES ('da-legacy', 'triage', 'acknowledge', 'orch:legacy', '{}',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', now());"
psql_test -c "INSERT INTO public.agg_actions
  (id, client_token, kind, verb, object_ref, payload, author, created_at)
  VALUES ('da-current', 'ct-current-12345678', 'triage', 'acknowledge',
    'orch:item-1', '{}',
    '{\"kind\":\"agent\",\"id\":\"session-1\",\"label\":\"agent\"}', now());"
psql_test -c "INSERT INTO public.agg_actions
  (id, kind, verb, object_ref, payload, author, created_at)
  VALUES ('da-legacy-2', 'triage', 'acknowledge', 'orch:legacy-2', '{}',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', now());"

privileges="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.agg_actions'::regclass), ':',
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.shared_events'::regclass), ':',
  has_table_privilege('service_role', 'public.agg_actions', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_actions', 'DELETE')::text, ':',
  has_table_privilege('service_role', 'public.shared_events', 'DELETE')::text)")"
if [[ $privileges != "true:true:true:false:true" ]]; then
  echo "unexpected RLS/service_role privileges: $privileges" >&2
  exit 1
fi
echo "ok - RLS and service_role privileges"

# The service_role must actually be able to operate under RLS (it is
# modelled as BYPASSRLS above); a role that only holds grants but is
# blocked by RLS would pass the privilege probe above while being
# unusable in production.
svc_hash="$(printf '%064d' 7)"
docker exec -i "$container" psql -X -v ON_ERROR_STOP=1 -U service_role -d pm_actions_test -c "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, prev_hash, hash)
  VALUES ('event-service-role', now(), 'run-svc', 'comment', 'orch:item-1',
    'service_role write probe', '$svc_hash', '$svc_hash');"
svc_seen="$(docker exec -i "$container" psql -X -qAt -v ON_ERROR_STOP=1 -U service_role -d pm_actions_test -c "SELECT count(*) FROM public.shared_events WHERE id = 'event-service-role'")"
if [[ $svc_seen != "1" ]]; then
  echo "service_role could not read back its own event row under RLS" >&2
  exit 1
fi
docker exec -i "$container" psql -X -v ON_ERROR_STOP=1 -U service_role -d pm_actions_test -c "DELETE FROM public.shared_events WHERE id = 'event-service-role';"
echo "ok - service_role can write and read under RLS"

expect_rejected() {
  local label="$1"
  local sql="$2"
  if psql_test -c "$sql" >/dev/null 2>&1; then
    echo "expected database constraint rejection: $label" >&2
    exit 1
  fi
  echo "ok - rejected $label"
}

expect_rejected "duplicate client token" "INSERT INTO public.agg_actions
  (id, client_token, kind, verb, object_ref, payload, author, created_at)
  VALUES ('da-duplicate-token', 'ct-current-12345678', 'triage', 'acknowledge',
    'orch:item-2', '{}',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', now())"
expect_rejected "invalid action state" "INSERT INTO public.agg_actions
  (id, kind, verb, object_ref, payload, author, created_at, state)
  VALUES ('da-invalid-state', 'triage', 'acknowledge', 'orch:item-3', '{}',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', now(), 'pending')"
expect_rejected "invalid kind/verb pair" "INSERT INTO public.agg_actions
  (id, kind, verb, object_ref, payload, author, created_at)
  VALUES ('da-invalid-verb', 'status-request', 'acknowledge', 'orch:item-4', '{}',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', now())"
expect_rejected "non-object action payload" "INSERT INTO public.agg_actions
  (id, kind, verb, object_ref, payload, author, created_at)
  VALUES ('da-invalid-payload', 'triage', 'acknowledge', 'orch:item-5', '[]',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', now())"
expect_rejected "incomplete action author" "INSERT INTO public.agg_actions
  (id, kind, verb, object_ref, payload, author, created_at)
  VALUES ('da-invalid-author', 'triage', 'acknowledge', 'orch:item-6', '{}',
    '{\"kind\":\"drew\",\"id\":\"drew\"}', now())"

zero_hash="$(printf '%064d' 0)"
one_hash="$(printf '%064d' 1)"
psql_test -c "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, prev_hash, hash, action_id, idempotency_key)
  VALUES ('event-current', now(), 'run-1', 'action-applied', 'orch:item-1',
    'triage/acknowledge applied by run-1', '$zero_hash', '$one_hash',
    'da-current', 'action-result:da-current');"

# Existing JSON action-result events do not carry an action ID. Both new DB
# linkage fields may stay null when such legacy events are replayed.
psql_test -c "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, prev_hash, hash)
  VALUES ('event-legacy', now(), 'run-old', 'action-rejected', 'orch:legacy',
    'triage/acknowledge rejected by run-old', '$zero_hash', '$one_hash');"

expect_rejected "orphan action link" "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, prev_hash, hash, action_id, idempotency_key)
  VALUES ('event-orphan', now(), 'run-2', 'action-applied', 'orch:item-1', 'outcome',
    '$zero_hash', '$one_hash', 'missing-action', 'action-result:missing-action')"
expect_rejected "action link without idempotency key" "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, prev_hash, hash, action_id)
  VALUES ('event-no-key', now(), 'run-2', 'action-applied', 'orch:item-1', 'outcome',
    '$zero_hash', '$one_hash', 'da-current')"
expect_rejected "action link with mismatched idempotency key" "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, prev_hash, hash, action_id, idempotency_key)
  VALUES ('event-wrong-key', now(), 'run-2', 'action-applied', 'orch:item-1', 'outcome',
    '$zero_hash', '$one_hash', 'da-current', 'action-result:another-action')"
expect_rejected "duplicate outcome idempotency key" "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, prev_hash, hash, action_id, idempotency_key)
  VALUES ('event-retry', now(), 'run-1', 'action-applied', 'orch:item-1', 'retry',
    '$zero_hash', '$one_hash', 'da-current', 'action-result:da-current')"
expect_rejected "action link on non-outcome event" "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, prev_hash, hash, action_id, idempotency_key)
  VALUES ('event-wrong-kind', now(), 'run-1', 'comment', 'orch:item-1', 'wrong kind',
    '$zero_hash', '$one_hash', 'da-current', 'action-result:da-current')"
expect_rejected "malformed hash" "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, prev_hash, hash)
  VALUES ('event-bad-hash', now(), 'run-old', 'comment', 'orch:item-1', 'bad hash',
    'not-a-hash', '$one_hash')"
expect_rejected "authenticated but unasserted attribution" "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, attribution, prev_hash, hash)
  VALUES ('event-bad-attribution', now(), 'run-old', 'comment', 'orch:item-1', 'bad attribution',
    '{\"confidence\":\"authenticated\",\"asserted\":false}', '$zero_hash', '$one_hash')"
expect_rejected "attribution missing the asserted flag" "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, attribution, prev_hash, hash)
  VALUES ('event-missing-asserted', now(), 'run-old', 'comment', 'orch:item-1', 'missing asserted',
    '{\"confidence\":\"authenticated\"}', '$zero_hash', '$one_hash')"
expect_rejected "applied action without a result timestamp" "INSERT INTO public.agg_actions
  (id, kind, verb, object_ref, payload, author, created_at, state)
  VALUES ('da-applied-no-ts', 'triage', 'acknowledge', 'orch:item-7', '{}',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', now(), 'applied')"
expect_rejected "rejected non-duplicate action without a result timestamp" "INSERT INTO public.agg_actions
  (id, kind, verb, object_ref, payload, author, created_at, state)
  VALUES ('da-rejected-no-ts', 'triage', 'acknowledge', 'orch:item-8', '{}',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', now(), 'rejected')"
# ActionsStore.add() creates duplicate attempts directly in state rejected
# with duplicateOf and a result note but no consumer timestamp; those rows
# are valid audit history and must import losslessly.
psql_test -c "INSERT INTO public.agg_actions
  (id, kind, verb, object_ref, payload, author, created_at, state, duplicate_of_action_id, result_note)
  VALUES ('da-duplicate-rejected', 'triage', 'acknowledge', 'orch:item-1', '{}',
    '{\"kind\":\"agent\",\"id\":\"session-2\",\"label\":\"agent\"}', now(), 'rejected',
    'da-current', 'Duplicate answer; existing action da-current is new.');"
echo "ok - rejected duplicate without a consumer timestamp is accepted"
expect_rejected "empty idempotency key" "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, prev_hash, hash, idempotency_key)
  VALUES ('event-empty-key', now(), 'run-old', 'comment', 'orch:item-1', 'empty key',
    '$zero_hash', '$one_hash', '')"

# The raw timestamp strings are the hash inputs: an offset-spelled original
# must round-trip verbatim even though timestamptz normalizes the instant.
psql_test -c "INSERT INTO public.shared_events
  (id, event_at, ingested_at, event_at_raw, ingested_at_raw, actor, kind, ref, summary, prev_hash, hash)
  VALUES ('event-raw-ts', '2026-11-05T03:00:00+03:00', '2026-11-05T03:00:01+03:00',
    '2026-11-05T03:00:00+03:00', '2026-11-05T03:00:01+03:00',
    'run-old', 'comment', 'orch:item-1', 'raw timestamp preservation',
    '$zero_hash', '$one_hash');"
raw_seen="$(psql_test -Atc "SELECT event_at_raw || '|' || ingested_at_raw || '|' || (event_at AT TIME ZONE 'UTC')::text FROM public.shared_events WHERE id = 'event-raw-ts'")"
if [[ $raw_seen != "2026-11-05T03:00:00+03:00|2026-11-05T03:00:01+03:00|2026-11-05 00:00:00" ]]; then
  echo "raw timestamp strings did not round-trip: $raw_seen" >&2
  exit 1
fi
echo "ok - raw timestamp strings preserved alongside normalized timestamptz"

# The raw JSON serializations are hash inputs too: canonicalFields hashes
# JSON.stringify of the original attribution/source objects, and jsonb
# reorders object keys (shortest first), so only the verbatim text
# reproduces the original hash input.
psql_test -c "INSERT INTO public.shared_events
  (id, event_at, actor, kind, ref, summary, attribution, attribution_raw, source, source_raw, prev_hash, hash)
  VALUES ('event-raw-json', now(), 'run-old', 'comment', 'orch:item-1', 'raw json preservation',
    '{\"confidence\":\"unknown\",\"asserted\":false}',
    '{\"confidence\":\"unknown\",\"asserted\":false}',
    '{\"identity\":\"pm-stack/aggregator\",\"channel\":\"test\"}',
    '{\"identity\":\"pm-stack/aggregator\",\"channel\":\"test\"}',
    '$zero_hash', '$one_hash');"
raw_json_seen="$(psql_test -Atc "SELECT attribution_raw || '|' || source_raw FROM public.shared_events WHERE id = 'event-raw-json'")"
if [[ $raw_json_seen != '{"confidence":"unknown","asserted":false}|{"identity":"pm-stack/aggregator","channel":"test"}' ]]; then
  echo "raw JSON serializations did not round-trip: $raw_json_seen" >&2
  exit 1
fi
echo "ok - raw JSON serializations preserved alongside jsonb"

# Roll back the final force-RLS migration before testing individual
# table-creation rollback paths below. Those tests intentionally remove
# base tables, but this down migration targets the complete shared schema.
psql_test <"$down12"
rls_force_rollback="$(psql_test -Atc "SELECT count(*) FILTER (WHERE c.relforcerowsecurity)::text || ':' || count(*)::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = 'public' AND c.relrowsecurity")"
if [[ $rls_force_rollback != "0:23" ]]; then
  echo "force-RLS down migration did not restore owner bypass: $rls_force_rollback" >&2
  exit 1
fi
echo "ok - force-RLS rollback preserves enabled RLS and restores owner bypass"

if psql_test <"$down" >/dev/null 2>&1; then
  echo "down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - down migration protects non-empty tables"

# --- #6815 remote stores: shape, grants, and constraints --------------------
psql_test -c "INSERT INTO public.agg_activity_ingestion
  (source, checkpoint, seen_ids, source_status)
  VALUES ('watchdog', '{\"since\":\"2026-11-01T00:00:00Z\"}', ARRAY['d1','d2'],
    '{\"state\":\"current\"}');"
psql_test -c "INSERT INTO public.agg_activity_gaps
  (id, source, gap_from, gap_to, status, detected_at)
  VALUES ('gap-1', 'watchdog', '2026-11-01T00:00:00Z', '2026-11-01T01:00:00Z',
    'open', now());"
psql_test -c "INSERT INTO public.agg_usage_snapshots
  (snapshot_key, ts, service_id, metric_id, unit, source, value, observed_by)
  VALUES ('svc|metric|2026-11-01T00:00:00Z|5', '2026-11-01T00:00:00Z',
    'svc', 'metric', 'tokens', 'usage-snapshot', '5'::jsonb, 'pm-aggregator.service');"
psql_test -c "INSERT INTO public.agg_usage_snapshots
  (snapshot_key, ts, service_id, metric_id, unit, source, value, observed_by)
  VALUES ('svc|metric|2026-11-01T01:00:00Z|range', '2026-11-01T01:00:00Z',
    'svc', 'metric', 'percent', 'usage-snapshot',
    '{\"low\":10,\"high\":20}'::jsonb, 'pm-aggregator.service');"
psql_test -c "INSERT INTO public.agg_store_documents (store, version, document, writer)
  VALUES ('aa-last-good', 1, '{\"collector\":\"current\"}', 'fleet-feed-collector');"

agg_privs="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.agg_activity_ingestion'::regclass), ':',
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.agg_usage_snapshots'::regclass), ':',
  has_table_privilege('service_role', 'public.agg_activity_ingestion', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_usage_snapshots', 'DELETE')::text, ':',
  has_table_privilege('service_role', 'public.agg_store_documents', 'UPDATE')::text)")"
if [[ $agg_privs != "true:true:true:true:true" ]]; then
  echo "unexpected RLS/service_role privileges on #6815 tables: $agg_privs" >&2
  exit 1
fi
echo "ok - #6815 tables have RLS enabled and service_role grants"

expect_rejected "#6815 empty ingestion source" "INSERT INTO public.agg_activity_ingestion (source) VALUES ('  ')"
expect_rejected "#6815 unknown gap status" "INSERT INTO public.agg_activity_gaps
  (id, source, gap_from, gap_to, status, detected_at)
  VALUES ('gap-bad', 'watchdog', '2026-11-01T00:00:00Z', '2026-11-01T01:00:00Z',
    'closed', now())"
expect_rejected "#6815 reversed gap window" "INSERT INTO public.agg_activity_gaps
  (id, source, gap_from, gap_to, status, detected_at)
  VALUES ('gap-rev', 'watchdog', '2026-11-01T02:00:00Z', '2026-11-01T01:00:00Z',
    'open', now())"
expect_rejected "#6815 open gap with a resolution time" "INSERT INTO public.agg_activity_gaps
  (id, source, gap_from, gap_to, status, detected_at, resolved_at)
  VALUES ('gap-resolved', 'watchdog', '2026-11-01T00:00:00Z', '2026-11-01T01:00:00Z',
    'open', now(), now())"
expect_rejected "#6815 non-numeric snapshot value" "INSERT INTO public.agg_usage_snapshots
  (snapshot_key, ts, service_id, metric_id, unit, source, value, observed_by)
  VALUES ('bad', now(), 'svc', 'metric', 'tokens', 'src', '\"high\"'::jsonb, 'writer')"
expect_rejected "#6815 empty snapshot unit" "INSERT INTO public.agg_usage_snapshots
  (snapshot_key, ts, service_id, metric_id, unit, source, value, observed_by)
  VALUES ('bad-2', now(), 'svc', 'metric', ' ', 'src', '1'::jsonb, 'writer')"
expect_rejected "#6815 document version below 1" "INSERT INTO public.agg_store_documents (store, version, document)
  VALUES ('aa-last-good', 0, '{}')"

if psql_test <"$down2" >/dev/null 2>&1; then
  echo "#6815 down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - #6815 down migration protects non-empty tables"
psql_test -c 'DELETE FROM public.agg_store_documents; DELETE FROM public.agg_usage_snapshots;
  DELETE FROM public.agg_activity_gaps; DELETE FROM public.agg_activity_ingestion;'
psql_test <"$down2"
agg_remaining="$(psql_test -Atc "SELECT (to_regclass('public.agg_activity_ingestion') IS NULL
  AND to_regclass('public.agg_activity_gaps') IS NULL
  AND to_regclass('public.agg_usage_snapshots') IS NULL
  AND to_regclass('public.agg_store_documents') IS NULL)::text")"
if [[ $agg_remaining != true ]]; then
  echo "#6815 down migration left schema objects behind" >&2
  exit 1
fi
echo "ok - #6815 store tables created and removed by the paired migrations"

# --- #1744 shared_comments: shape, grants, and constraints ------------------
psql_test -c "INSERT INTO public.shared_comments
  (id, object_ref, kind, author, body, created_at, triage_state)
  VALUES ('dc-1', 'orch:item-1', 'message',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', 'hello',
    '2026-11-01T00:00:00Z', 'new');"
psql_test -c "INSERT INTO public.shared_comments
  (id, object_ref, kind, author, body, created_at, github_ref, github_state)
  VALUES ('dc-2', 'orch:item-2', 'github',
    '{\"kind\":\"agent\",\"id\":\"session-1\",\"label\":\"agent\"}', 'post me',
    '2026-11-01T01:00:00Z', 'developing-today/code#7', 'pending');"

cm_privs="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.shared_comments'::regclass), ':',
  has_table_privilege('service_role', 'public.shared_comments', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.shared_comments', 'DELETE')::text)")"
if [[ $cm_privs != "true:true:false" ]]; then
  echo "unexpected RLS/service_role privileges on shared_comments: $cm_privs" >&2
  exit 1
fi
echo "ok - shared_comments has RLS enabled and service_role grants"

expect_rejected "#1744 unknown comment kind" "INSERT INTO public.shared_comments
  (id, object_ref, kind, author, body, created_at)
  VALUES ('dc-bad-kind', 'orch:item-3', 'memo',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', 'x', now())"
expect_rejected "#1744 incomplete comment author" "INSERT INTO public.shared_comments
  (id, object_ref, kind, author, body, created_at)
  VALUES ('dc-bad-author', 'orch:item-3', 'note',
    '{\"kind\":\"drew\",\"id\":\"drew\"}', 'x', now())"
expect_rejected "#1744 pending github comment without a ref" "INSERT INTO public.shared_comments
  (id, object_ref, kind, author, body, created_at, github_state)
  VALUES ('dc-bad-pending', 'orch:item-3', 'github',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', 'x', now(), 'pending')"
expect_rejected "#1744 malformed github ref" "INSERT INTO public.shared_comments
  (id, object_ref, kind, author, body, created_at, github_ref, github_state)
  VALUES ('dc-bad-ref', 'orch:item-3', 'github',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', 'x', now(), 'not-a-ref', 'pending')"
expect_rejected "#1744 unknown triage state" "INSERT INTO public.shared_comments
  (id, object_ref, kind, author, body, created_at, triage_state)
  VALUES ('dc-bad-triage', 'orch:item-3', 'message',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', 'x', now(), 'later')"

if psql_test <"$down3" >/dev/null 2>&1; then
  echo "#1744 down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - #1744 down migration protects non-empty tables"
psql_test -c 'DELETE FROM public.shared_comments;'
psql_test <"$down3"
cm_remaining="$(psql_test -Atc "SELECT (to_regclass('public.shared_comments') IS NULL)::text")"
if [[ $cm_remaining != true ]]; then
  echo "#1744 down migration left schema objects behind" >&2
  exit 1
fi
echo "ok - shared_comments created and removed by the paired migrations"

# --- #1744 roadmap annotations: shape, grants, and constraints --------------
psql_test -c "INSERT INTO public.agg_roadmap_annotations
  (id, stable_ref, kind, annotation_date, author, body, created_at)
  VALUES ('ra-1', 'roadmap:row-1', 'decision', '2026-11-01',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', 'ship it',
    '2026-11-01T00:00:00Z');"
psql_test -c "INSERT INTO public.agg_roadmap_annotation_aliases
  (alias_ref, stable_ref)
  VALUES ('roadmap:row-1-old', 'roadmap:row-1');"

ra_privs="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.agg_roadmap_annotations'::regclass), ':',
  has_table_privilege('service_role', 'public.agg_roadmap_annotations', 'INSERT')::text, ':',
  has_table_privilege('service_role', 'public.agg_roadmap_annotations', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_roadmap_annotations', 'DELETE')::text)")"
if [[ $ra_privs != "true:true:false:false" ]]; then
  echo "unexpected RLS/service_role privileges on agg_roadmap_annotations: $ra_privs" >&2
  exit 1
fi
echo "ok - agg_roadmap_annotations has RLS enabled and append-only service_role grants"

expect_rejected "#1744 unknown annotation kind" "INSERT INTO public.agg_roadmap_annotations
  (id, stable_ref, kind, annotation_date, author, body, created_at)
  VALUES ('ra-bad-kind', 'roadmap:row-1', 'memo', '2026-11-01',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', 'x', now())"
expect_rejected "#1744 impossible annotation date" "INSERT INTO public.agg_roadmap_annotations
  (id, stable_ref, kind, annotation_date, author, body, created_at)
  VALUES ('ra-bad-date', 'roadmap:row-1', 'context', '2026-02-30',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', 'x', now())"
expect_rejected "#1744 incomplete annotation author" "INSERT INTO public.agg_roadmap_annotations
  (id, stable_ref, kind, annotation_date, author, body, created_at)
  VALUES ('ra-bad-author', 'roadmap:row-1', 'context', '2026-11-01',
    '{\"kind\":\"drew\",\"id\":\"drew\"}', 'x', now())"
expect_rejected "#1744 empty annotation body" "INSERT INTO public.agg_roadmap_annotations
  (id, stable_ref, kind, annotation_date, author, body, created_at)
  VALUES ('ra-bad-body', 'roadmap:row-1', 'context', '2026-11-01',
    '{\"kind\":\"drew\",\"id\":\"drew\",\"label\":\"Drew\"}', '  ', now())"
expect_rejected "#1744 self alias" "INSERT INTO public.agg_roadmap_annotation_aliases
  (alias_ref, stable_ref) VALUES ('roadmap:row-1', 'roadmap:row-1')"

if psql_test <"$down4" >/dev/null 2>&1; then
  echo "#1744 roadmap down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - #1744 roadmap down migration protects non-empty tables"
psql_test -c 'DELETE FROM public.agg_roadmap_annotation_aliases; DELETE FROM public.agg_roadmap_annotations;'
psql_test <"$down4"
ra_remaining="$(psql_test -Atc "SELECT (to_regclass('public.agg_roadmap_annotations') IS NULL
  AND to_regclass('public.agg_roadmap_annotation_aliases') IS NULL)::text")"
if [[ $ra_remaining != true ]]; then
  echo "#1744 roadmap down migration left schema objects behind" >&2
  exit 1
fi
echo "ok - roadmap annotation tables created and removed by the paired migrations"

# --- #1744 agg_views: shape, grants, and constraints --------------------------
psql_test -c "INSERT INTO public.agg_views
  (id, name, owner, filters, is_default, created_at, updated_at)
  VALUES ('vw-1', 'Alpha', 'drew:drew', '{\"repo\":\"developing-today/code\"}', true,
    '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z');"

vw_privs="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.agg_views'::regclass), ':',
  has_table_privilege('service_role', 'public.agg_views', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_views', 'DELETE')::text)")"
if [[ $vw_privs != "true:true:true" ]]; then
  echo "unexpected RLS/service_role privileges on agg_views: $vw_privs" >&2
  exit 1
fi
echo "ok - agg_views has RLS enabled and service_role grants"

expect_rejected "#1744 duplicate view name for owner (case-insensitive)" "INSERT INTO public.agg_views
  (id, name, owner, filters, created_at, updated_at)
  VALUES ('vw-2', 'alpha', 'drew:drew', '{\"repo\":\"x/y\"}', now(), now())"
expect_rejected "#1744 second default view for owner" "INSERT INTO public.agg_views
  (id, name, owner, filters, is_default, created_at, updated_at)
  VALUES ('vw-3', 'Beta', 'drew:drew', '{\"repo\":\"x/y\"}', true, now(), now())"
expect_rejected "#1744 empty view filters" "INSERT INTO public.agg_views
  (id, name, owner, filters, created_at, updated_at)
  VALUES ('vw-4', 'Gamma', 'drew:drew', '{}', now(), now())"
expect_rejected "#1744 overlong view name" "INSERT INTO public.agg_views
  (id, name, owner, filters, created_at, updated_at)
  VALUES ('vw-5', repeat('x', 121), 'drew:drew', '{\"repo\":\"x/y\"}', now(), now())"

if psql_test <"$down5" >/dev/null 2>&1; then
  echo "#1744 agg_views down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - #1744 agg_views down migration protects non-empty tables"
psql_test -c 'DELETE FROM public.agg_views;'
psql_test <"$down5"
vw_remaining="$(psql_test -Atc "SELECT (to_regclass('public.agg_views') IS NULL)::text")"
if [[ $vw_remaining != true ]]; then
  echo "#1744 agg_views down migration left schema objects behind" >&2
  exit 1
fi
echo "ok - agg_views created and removed by the paired migrations"

# --- #1744 agg_alerts_*: shape, grants, and constraints -----------------------
psql_test -c "INSERT INTO public.agg_alerts_incidents
  (id, source, incident_key, severity, title)
  VALUES ('inc-1', 'svc-a', 'k1', 'critical', 'Disk full');"
psql_test -c "INSERT INTO public.agg_alerts_incident_events
  (id, incident_id, kind, detail)
  VALUES (1, 'inc-1', 'opened', '{\"occurrences\":1}');"
psql_test -c "INSERT INTO public.agg_alerts_notification_sends
  (id, class, object_ref, incident_id, outcome)
  VALUES (1, 'incident', 'incident:inc-1', 'inc-1', 'sent');"

al_privs="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.agg_alerts_incidents'::regclass), ':',
  has_table_privilege('service_role', 'public.agg_alerts_incidents', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_alerts_incidents', 'DELETE')::text, ':',
  has_table_privilege('service_role', 'public.agg_alerts_incident_events', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_alerts_notification_sends', 'UPDATE')::text)")"
if [[ $al_privs != "true:true:false:false:true" ]]; then
  echo "unexpected RLS/service_role privileges on agg_alerts_*: $al_privs" >&2
  exit 1
fi
echo "ok - agg_alerts_* have RLS enabled and service_role grants"

expect_rejected "#1744 bad incident severity" "INSERT INTO public.agg_alerts_incidents
  (id, source, incident_key, severity, title)
  VALUES ('inc-2', 'svc-a', 'k2', 'fatal', 'x')"
expect_rejected "#1744 duplicate open incident key" "INSERT INTO public.agg_alerts_incidents
  (id, source, incident_key, severity, title)
  VALUES ('inc-3', 'svc-a', 'k1', 'warning', 'dup')"
expect_rejected "#1744 bad incident event kind" "INSERT INTO public.agg_alerts_incident_events
  (id, incident_id, kind) VALUES (2, 'inc-1', 'exploded')"
expect_rejected "#1744 incident event for a missing incident" "INSERT INTO public.agg_alerts_incident_events
  (id, incident_id, kind) VALUES (3, 'missing', 'opened')"
expect_rejected "#1744 notification send for a missing incident" "INSERT INTO public.agg_alerts_notification_sends
  (id, class, object_ref, incident_id, outcome)
  VALUES (2, 'incident', 'incident:missing', 'missing', 'sent')"

if psql_test <"$down6" >/dev/null 2>&1; then
  echo "#1744 agg_alerts down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - #1744 agg_alerts down migration protects non-empty tables"
psql_test -c 'DELETE FROM public.agg_alerts_notification_sends; DELETE FROM public.agg_alerts_incident_events; DELETE FROM public.agg_alerts_incidents;'
psql_test <"$down6"
al_remaining="$(psql_test -Atc "SELECT (to_regclass('public.agg_alerts_incidents') IS NULL
  AND to_regclass('public.agg_alerts_incident_events') IS NULL
  AND to_regclass('public.agg_alerts_notification_sends') IS NULL)::text")"
if [[ $al_remaining != true ]]; then
  echo "#1744 agg_alerts down migration left schema objects behind" >&2
  exit 1
fi
echo "ok - agg_alerts_* tables created and removed by the paired migrations"

# --- #1744 shared_items / shared_links: shape, grants, constraints ------------
psql_test -c "INSERT INTO public.shared_items
  (ref, repo, number, kind, url, api_url, title, state, created_at,
   updated_at, source_updated_at, fetched_at)
  VALUES ('developing-today/code#1744', 'developing-today/code', 1744,
   'issue', 'https://github.com/developing-today/code/issues/1744',
   'https://api.github.com/repos/developing-today/code/issues/1744',
   'pm stack: centralize', 'open', now(), now(), now(), now());"
psql_test -c "INSERT INTO public.shared_links
  (subject, ref, relation, created_at)
  VALUES ('kaneo:proj/task-1', 'developing-today/code#1744', 'tracks', now());"
psql_test -c "INSERT INTO public.shared_links
  (subject, ref, created_at)
  VALUES ('gh:developing-today/code#1', 'developing-today/code#1744', now());"

si_privs="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.shared_items'::regclass), ':',
  has_table_privilege('service_role', 'public.shared_items', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.shared_items', 'DELETE')::text, ':',
  has_table_privilege('service_role', 'public.shared_links', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.shared_links', 'DELETE')::text)")"
if [[ $si_privs != "true:true:false:true:false" ]]; then
  echo "unexpected RLS/service_role privileges on shared_items/shared_links: $si_privs" >&2
  exit 1
fi
echo "ok - shared_items/shared_links have RLS enabled and service_role grants"

si_defaults="$(psql_test -Atc "SELECT concat(draft::text, ':', merged::text, ':', labels::text, ':', assignees::text)
  FROM public.shared_items WHERE ref = 'developing-today/code#1744'")"
if [[ $si_defaults != "false:false:[]:[]" ]]; then
  echo "unexpected shared_items defaults: $si_defaults" >&2
  exit 1
fi
si_relation="$(psql_test -Atc "SELECT relation FROM public.shared_links
  WHERE subject = 'gh:developing-today/code#1'")"
if [[ $si_relation != "relates" ]]; then
  echo "unexpected shared_links default relation: $si_relation" >&2
  exit 1
fi
echo "ok - shared_items/shared_links defaults match the projector contract"

expect_rejected "#1744 bad shared item kind" "INSERT INTO public.shared_items
  (ref, repo, number, kind, url, api_url, title, state, created_at,
   updated_at, source_updated_at, fetched_at)
  VALUES ('o/r#2', 'o/r', 2, 'task', 'u', 'a', 't', 'open', now(), now(), now(), now())"
expect_rejected "#1744 bad shared item state" "INSERT INTO public.shared_items
  (ref, repo, number, kind, url, api_url, title, state, created_at,
   updated_at, source_updated_at, fetched_at)
  VALUES ('o/r#3', 'o/r', 3, 'issue', 'u', 'a', 't', 'merged', now(), now(), now(), now())"
expect_rejected "#1744 duplicate link triple" "INSERT INTO public.shared_links
  (subject, ref, relation, created_at)
  VALUES ('kaneo:proj/task-1', 'developing-today/code#1744', 'tracks', now())"
expect_rejected "#1744 link for a missing item" "INSERT INTO public.shared_links
  (subject, ref, created_at)
  VALUES ('kaneo:proj/task-1', 'o/r#404', now())"
expect_rejected "#1744 delete of a linked item" "DELETE FROM public.shared_items
  WHERE ref = 'developing-today/code#1744'"

if psql_test <"$down7" >/dev/null 2>&1; then
  echo "#1744 shared_items/shared_links down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - #1744 shared_items/shared_links down migration protects non-empty tables"
psql_test -c 'DELETE FROM public.shared_links; DELETE FROM public.shared_items;'
psql_test <"$down7"
si_remaining="$(psql_test -Atc "SELECT (to_regclass('public.shared_items') IS NULL
  AND to_regclass('public.shared_links') IS NULL)::text")"
if [[ $si_remaining != true ]]; then
  echo "#1744 shared_items/shared_links down migration left schema objects behind" >&2
  exit 1
fi
echo "ok - shared_items/shared_links created and removed by the paired migrations"

# --- #1744 agg_quota_current_*: shape, grants, and constraints ----------------
psql_test -c "INSERT INTO public.agg_quota_current_entries
  (service_id, provider_id, provider_name, state, measured_at, source,
   credential_source, generated_at)
  VALUES ('claude', 'claude-code', 'Claude', 'ok', now(), 'gatherer',
   'claude-code', now());"
psql_test -c "INSERT INTO public.agg_quota_current_windows
  (service_id, provider_id, name, value, pct_of_limit, window_seconds,
   measured_at, source, state)
  VALUES ('claude', 'claude-code', 'weekly', 42, 0.5, 604800, now(),
   'gatherer', 'ok');"

qc_privs="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.agg_quota_current_entries'::regclass), ':',
  has_table_privilege('service_role', 'public.agg_quota_current_entries', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_quota_current_entries', 'DELETE')::text, ':',
  has_table_privilege('service_role', 'public.agg_quota_current_windows', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_quota_current_windows', 'DELETE')::text)")"
if [[ $qc_privs != "true:true:false:true:false" ]]; then
  echo "unexpected RLS/service_role privileges on agg_quota_current_*: $qc_privs" >&2
  exit 1
fi
echo "ok - agg_quota_current_* have RLS enabled and service_role grants"

expect_rejected "#1744 bad quota entry state" "INSERT INTO public.agg_quota_current_entries
  (service_id, provider_id, provider_name, state, measured_at, source, generated_at)
  VALUES ('svc', 'p2', 'P', 'fresh', now(), 'g', now())"
expect_rejected "#1744 bad quota credential source" "INSERT INTO public.agg_quota_current_entries
  (service_id, provider_id, provider_name, state, measured_at, source,
   credential_source, generated_at)
  VALUES ('svc', 'p3', 'P', 'ok', now(), 'g', 'vault', now())"
expect_rejected "#1744 negative quota window value" "INSERT INTO public.agg_quota_current_windows
  (service_id, provider_id, name, value, measured_at, source, state)
  VALUES ('claude', 'claude-code', 'daily', -1, now(), 'g', 'ok')"
expect_rejected "#1744 bad quota window state" "INSERT INTO public.agg_quota_current_windows
  (service_id, provider_id, name, measured_at, source, state)
  VALUES ('claude', 'claude-code', 'daily', now(), 'g', 'unconfigured')"
expect_rejected "#1744 quota window for a missing entry" "INSERT INTO public.agg_quota_current_windows
  (service_id, provider_id, name, measured_at, source, state)
  VALUES ('nope', 'nope', 'weekly', now(), 'g', 'ok')"
expect_rejected "#1744 delete of a quota entry with windows" "DELETE FROM public.agg_quota_current_entries
  WHERE service_id = 'claude' AND provider_id = 'claude-code'"

if psql_test <"$down8" >/dev/null 2>&1; then
  echo "#1744 agg_quota_current down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - #1744 agg_quota_current down migration protects non-empty tables"
psql_test -c 'DELETE FROM public.agg_quota_current_windows; DELETE FROM public.agg_quota_current_entries;'
psql_test <"$down8"
qc_remaining="$(psql_test -Atc "SELECT (to_regclass('public.agg_quota_current_entries') IS NULL
  AND to_regclass('public.agg_quota_current_windows') IS NULL)::text")"
if [[ $qc_remaining != true ]]; then
  echo "#1744 agg_quota_current down migration left schema objects behind" >&2
  exit 1
fi
echo "ok - agg_quota_current_* created and removed by the paired migrations"

# --- #1744 agg_coverage_*: shape, grants, and constraints ---------------------
psql_test -c "INSERT INTO public.agg_coverage_reports
  (slot, generated_at, anchor_at)
  VALUES ('current', now(), '2026-11-24T00:00:00Z');"
psql_test -c "INSERT INTO public.agg_coverage_repos
  (slot, repo, open_issues, gate_now, gate_next, stale_open_issues,
   pool_items, pool_unset_status, pool_unset_area)
  VALUES ('current', 'developing-today/code', 1200, 3, 9, 400, 55, 2, 1);"
psql_test -c "INSERT INTO public.agg_coverage_repos
  (slot, repo) VALUES ('current', 'developing-today/fleet');"

cv_privs="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.agg_coverage_reports'::regclass), ':',
  has_table_privilege('service_role', 'public.agg_coverage_reports', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_coverage_reports', 'DELETE')::text, ':',
  has_table_privilege('service_role', 'public.agg_coverage_repos', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_coverage_repos', 'DELETE')::text)")"
if [[ $cv_privs != "true:true:false:true:false" ]]; then
  echo "unexpected RLS/service_role privileges on agg_coverage_*: $cv_privs" >&2
  exit 1
fi
echo "ok - agg_coverage_* have RLS enabled and service_role grants"

expect_rejected "#1744 bad coverage slot" "INSERT INTO public.agg_coverage_reports
  (slot, generated_at) VALUES ('yesterday', now())"
expect_rejected "#1744 negative coverage count" "INSERT INTO public.agg_coverage_repos
  (slot, repo, open_issues) VALUES ('current', 'o/r', -1)"
expect_rejected "#1744 coverage repo for a missing report" "INSERT INTO public.agg_coverage_repos
  (slot, repo) VALUES ('weekly', 'developing-today/code')"
expect_rejected "#1744 delete of a coverage report with repos" "DELETE FROM public.agg_coverage_reports
  WHERE slot = 'current'"

if psql_test <"$down9" >/dev/null 2>&1; then
  echo "#1744 agg_coverage down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - #1744 agg_coverage down migration protects non-empty tables"
psql_test -c 'DELETE FROM public.agg_coverage_repos; DELETE FROM public.agg_coverage_reports;'
psql_test <"$down9"
cv_remaining="$(psql_test -Atc "SELECT (to_regclass('public.agg_coverage_reports') IS NULL
  AND to_regclass('public.agg_coverage_repos') IS NULL)::text")"
if [[ $cv_remaining != true ]]; then
  echo "#1744 agg_coverage down migration left schema objects behind" >&2
  exit 1
fi
echo "ok - agg_coverage_* created and removed by the paired migrations"

# --- #1744 agg_feed_snapshots: shape, grants, and constraints ----------------
feed_hash="$(printf '%064d' 7)"
psql_test -c "INSERT INTO public.agg_feed_snapshots
  (generated_at, version, hash, payload)
  VALUES ('2026-11-29T00:00:00Z', 1, '$feed_hash', '{\"version\": 1}');"

fd_privs="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.agg_feed_snapshots'::regclass), ':',
  has_table_privilege('service_role', 'public.agg_feed_snapshots', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_feed_snapshots', 'DELETE')::text)")"
if [[ $fd_privs != "true:false:true" ]]; then
  echo "unexpected RLS/service_role privileges on agg_feed_snapshots: $fd_privs" >&2
  exit 1
fi
echo "ok - agg_feed_snapshots has RLS enabled and service_role grants"

expect_rejected "#1744 feed version other than 1" "INSERT INTO public.agg_feed_snapshots
  (generated_at, version, hash, payload)
  VALUES ('2026-11-29T01:00:00Z', 2, '$feed_hash', '{\"version\": 2}')"
expect_rejected "#1744 malformed feed content hash" "INSERT INTO public.agg_feed_snapshots
  (generated_at, version, hash, payload)
  VALUES ('2026-11-29T01:00:00Z', 1, 'not-a-hash', '{\"version\": 1}')"
expect_rejected "#1744 non-object feed payload" "INSERT INTO public.agg_feed_snapshots
  (generated_at, version, hash, payload)
  VALUES ('2026-11-29T01:00:00Z', 1, '$feed_hash', '[1, 2]')"
expect_rejected "#1744 duplicate feed snapshot instant" "INSERT INTO public.agg_feed_snapshots
  (generated_at, version, hash, payload)
  VALUES ('2026-11-29T00:00:00Z', 1, '$feed_hash', '{\"version\": 1}')"

if psql_test <"$down10" >/dev/null 2>&1; then
  echo "#1744 agg_feed down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - #1744 agg_feed down migration protects non-empty tables"
psql_test -c 'DELETE FROM public.agg_feed_snapshots;'
psql_test <"$down10"
fd_remaining="$(psql_test -Atc "SELECT (to_regclass('public.agg_feed_snapshots') IS NULL)::text")"
if [[ $fd_remaining != true ]]; then
  echo "#1744 agg_feed down migration left schema objects behind" >&2
  exit 1
fi
echo "ok - agg_feed_snapshots created and removed by the paired migrations"
# --- #1744 agg_identity_sessions: shape, grants, and constraints -------------
psql_test -c "INSERT INTO public.agg_identity_sessions
  (source, id, label, agent_id, agent_label, status, provenance,
   tokens_total, task_refs)
  VALUES ('opencode-sandbox', 'ses_1', 'Session one', 'opencode:main',
    'OpenCode main', 'idle', 'asserted-legacy', 1200,
    ARRAY['developing-today/code#1744']);"
psql_test -c "INSERT INTO public.agg_identity_sessions
  (source, id, label, agent_id, agent_label, status)
  VALUES ('claude-code', 'ses_1', 'Session one (claude)', 'claude-code',
    'Muse', 'in-progress');"

id_privs="$(psql_test -Atc "SELECT concat(
  (SELECT relrowsecurity::text FROM pg_class WHERE oid = 'public.agg_identity_sessions'::regclass), ':',
  has_table_privilege('service_role', 'public.agg_identity_sessions', 'UPDATE')::text, ':',
  has_table_privilege('service_role', 'public.agg_identity_sessions', 'DELETE')::text)")"
if [[ $id_privs != "true:true:false" ]]; then
  echo "unexpected RLS/service_role privileges on agg_identity_sessions: $id_privs" >&2
  exit 1
fi
echo "ok - agg_identity_sessions has RLS enabled and service_role grants"

expect_rejected "#1744 unknown registry source" "INSERT INTO public.agg_identity_sessions
  (source, id, label, agent_id, agent_label, status)
  VALUES ('carrier-pigeon', 'ses_9', 'S', 'a', 'A', 'idle')"
expect_rejected "#1744 unknown registry provenance" "INSERT INTO public.agg_identity_sessions
  (source, id, label, agent_id, agent_label, status, provenance)
  VALUES ('cron', 'ses_9', 'S', 'a', 'A', 'idle', 'claimed')"
expect_rejected "#1744 negative registry tokens" "INSERT INTO public.agg_identity_sessions
  (source, id, label, agent_id, agent_label, status, tokens_total)
  VALUES ('cron', 'ses_9', 'S', 'a', 'A', 'idle', -1)"
expect_rejected "#1744 duplicate registry identity" "INSERT INTO public.agg_identity_sessions
  (source, id, label, agent_id, agent_label, status)
  VALUES ('opencode-sandbox', 'ses_1', 'S', 'a', 'A', 'idle')"

if psql_test <"$down11" >/dev/null 2>&1; then
  echo "#1744 agg_identity down migration should refuse populated tables" >&2
  exit 1
fi
echo "ok - #1744 agg_identity down migration protects non-empty tables"
psql_test -c 'DELETE FROM public.agg_identity_sessions;'
psql_test <"$down11"
id_remaining="$(psql_test -Atc "SELECT (to_regclass('public.agg_identity_sessions') IS NULL)::text")"
if [[ $id_remaining != true ]]; then
  echo "#1744 agg_identity down migration left schema objects behind" >&2
  exit 1
fi
echo "ok - agg_identity_sessions created and removed by the paired migrations"

# Roll back the orchestration shape migrations in reverse order after
# force-RLS has restored ordinary table-owner access.
psql_test <"$orch_tier_down"
psql_test <"$orch_down"

psql_test -c 'DELETE FROM public.shared_events; DELETE FROM public.agg_actions;'
psql_test <"$down"
remaining="$(psql_test -Atc "SELECT (to_regclass('public.agg_actions') IS NULL AND to_regclass('public.shared_events') IS NULL)::text")"
if [[ $remaining != true ]]; then
  echo "down migration left schema objects behind" >&2
  exit 1
fi

echo "ok - migration constraints and rollback verified on disposable PostgreSQL 16"
