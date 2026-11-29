CREATE TABLE shared_items ( ref text PRIMARY KEY CHECK (trim(ref) <> ''), repo text NOT NULL CHECK (trim(repo) <> ''), number integer NOT NULL CHECK (number > 0), kind text NOT NULL CHECK (kind IN ('issue', 'pr')), url text NOT NULL CHECK (trim(url) <> ''), api_url text NOT NULL CHECK (trim(api_url) <> ''), title text NOT NULL, state text NOT NULL CHECK (state IN ('open', 'closed')), state_reason text, draft INTEGER NOT NULL DEFAULT 0, merged INTEGER NOT NULL DEFAULT 0, author text, labels TEXT NOT NULL DEFAULT '[]', assignees TEXT NOT NULL DEFAULT '[]', created_at TEXT NOT NULL, updated_at TEXT NOT NULL, closed_at TEXT, merged_at TEXT, source_updated_at TEXT NOT NULL, fetched_at TEXT NOT NULL );
CREATE INDEX shared_items_repo_idx ON shared_items (repo);
CREATE INDEX shared_items_state_idx ON shared_items (state);
CREATE INDEX shared_items_kind_idx ON shared_items (kind);
CREATE TABLE shared_links ( subject text NOT NULL CHECK (trim(subject) <> ''), ref text NOT NULL REFERENCES shared_items(ref) ON DELETE RESTRICT CHECK (trim(ref) <> ''), relation text NOT NULL DEFAULT 'relates' CHECK (trim(relation) <> ''), note text, created_by text, created_at TEXT NOT NULL, PRIMARY KEY (subject, ref, relation) );
CREATE INDEX shared_links_subject_idx ON shared_links (subject);
CREATE INDEX shared_links_ref_idx ON shared_links (ref);
