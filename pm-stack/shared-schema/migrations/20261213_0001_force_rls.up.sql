-- Make every RLS-enabled table in the shared-schema migration surface
-- subject to row-level security even for its table owner. Keep the owner
-- access path viable: refuse the migration unless each table owner is a
-- superuser or has BYPASSRLS.
-- turso: omit-postgres-only-block
do $$
declare
  unsafe_tables text;
begin
  select string_agg(
      format('%I.%I (exists=%s, rls=%s, owner=%I)',
        'public',
        target.table_name,
        c.oid is not null,
        coalesce(c.relrowsecurity, false),
        coalesce(owner.rolname, '<missing>')),
      ', ')
    into unsafe_tables
  from (values
    ('agg_actions'),
    ('agg_activity_gaps'),
    ('agg_activity_ingestion'),
    ('agg_alerts_incident_events'),
    ('agg_alerts_incidents'),
    ('agg_alerts_notification_sends'),
    ('agg_coverage_reports'),
    ('agg_coverage_repos'),
    ('agg_feed_snapshots'),
    ('agg_identity_sessions'),
    ('agg_quota_current_entries'),
    ('agg_quota_current_windows'),
    ('agg_roadmap_annotation_aliases'),
    ('agg_roadmap_annotations'),
    ('agg_store_documents'),
    ('agg_usage_snapshots'),
    ('agg_views'),
    ('orch_items'),
    ('orch_runs'),
    ('shared_comments'),
    ('shared_events'),
    ('shared_items'),
    ('shared_links')
  ) as target(table_name)
  left join pg_namespace n on n.nspname = 'public'
  left join pg_class c on c.relnamespace = n.oid and c.relname = target.table_name
  left join pg_roles owner on owner.oid = c.relowner
  where c.oid is null
     or not c.relrowsecurity
     or not (owner.rolsuper or owner.rolbypassrls);

  if unsafe_tables is not null then
    raise exception '20261213_0001_force_rls would block table-owner access or targets are not RLS-enabled: %', unsafe_tables;
  end if;
end
$$;

alter table public.agg_actions force row level security;
alter table public.agg_activity_gaps force row level security;
alter table public.agg_activity_ingestion force row level security;
alter table public.agg_alerts_incident_events force row level security;
alter table public.agg_alerts_incidents force row level security;
alter table public.agg_alerts_notification_sends force row level security;
alter table public.agg_coverage_reports force row level security;
alter table public.agg_coverage_repos force row level security;
alter table public.agg_feed_snapshots force row level security;
alter table public.agg_identity_sessions force row level security;
alter table public.agg_quota_current_entries force row level security;
alter table public.agg_quota_current_windows force row level security;
alter table public.agg_roadmap_annotation_aliases force row level security;
alter table public.agg_roadmap_annotations force row level security;
alter table public.agg_store_documents force row level security;
alter table public.agg_usage_snapshots force row level security;
alter table public.agg_views force row level security;
alter table public.orch_items force row level security;
alter table public.orch_runs force row level security;
alter table public.shared_comments force row level security;
alter table public.shared_events force row level security;
alter table public.shared_items force row level security;
alter table public.shared_links force row level security;
