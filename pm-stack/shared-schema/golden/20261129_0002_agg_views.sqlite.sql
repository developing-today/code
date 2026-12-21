CREATE TABLE agg_views ( id text PRIMARY KEY CHECK (trim(id) <> ''), name text NOT NULL CHECK (trim(name) <> '' AND length(name) <= 120), owner text NOT NULL CHECK (trim(owner) <> ''), filters TEXT NOT NULL CHECK ( json_type(filters) = 'object' AND filters <> '{}' ), is_default INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, updated_at TEXT NOT NULL );
CREATE UNIQUE INDEX agg_views_owner_name_idx ON agg_views (owner, lower(name));
CREATE UNIQUE INDEX agg_views_owner_default_idx ON agg_views (owner) WHERE is_default;
