-- #1744 down migration for the roadmap-annotation tables. Refuses to
-- drop either table while it still holds rows: a rollback must
-- export/replay the rows to the roadmap-annotations.json file store
-- first (the file backend is the rollback target, and it must not
-- silently lose annotations or aliases the DB is ahead of).
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM public.agg_roadmap_annotations) THEN
    RAISE EXCEPTION 'refusing to drop non-empty agg_roadmap_annotations; export rows to the roadmap-annotations.json file store first';
  END IF;
  IF EXISTS (SELECT 1 FROM public.agg_roadmap_annotation_aliases) THEN
    RAISE EXCEPTION 'refusing to drop non-empty agg_roadmap_annotation_aliases; export rows to the roadmap-annotations.json file store first';
  END IF;
END $$;

DROP TABLE public.agg_roadmap_annotation_aliases;
DROP TABLE public.agg_roadmap_annotations;
