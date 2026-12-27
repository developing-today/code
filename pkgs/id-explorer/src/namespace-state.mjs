// Private catalog projections shared by claim, delegation and control.
// The initial signed claim is immutable. Only the live spelling is unique.
export function initializeNames({ sql, atomic }) {
  if (sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='namespace_spelling'").length) return;
  atomic(() => {
    // Upgrade the first private catalog schema without touching the
    // committed claim bytes. Retain both old tables as read-only evidence.
    const old = sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='named_namespace_claims'").length;
    if (old) {
      sql("ALTER TABLE named_namespace_activity RENAME TO original_named_activity");
      sql("ALTER TABLE named_namespace_claims RENAME TO original_named_claims");
      sql("DROP TRIGGER immutable_named_claim_update");
      sql("DROP TRIGGER immutable_named_claim_delete");
      for (const table of ["original_named_activity", "original_named_claims"])
        for (const op of ["UPDATE", "DELETE", "INSERT"]) sql(`CREATE TRIGGER retain_${table}_${op}
          BEFORE ${op} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable migration evidence'); END`);
    }
    sql(`CREATE TABLE named_namespace_claims(
      id TEXT PRIMARY KEY, actor TEXT NOT NULL REFERENCES primary_namespaces(actor),
      normalized TEXT NOT NULL, skeleton TEXT NOT NULL, created INTEGER NOT NULL,
      classification TEXT NOT NULL CHECK(classification IN ('public','internal','private')),
      genesis BLOB NOT NULL, claim_id TEXT UNIQUE NOT NULL, claim TEXT NOT NULL)`);
    for (const op of ["update", "delete"]) sql(`CREATE TRIGGER immutable_named_claim_${op}
      BEFORE ${op} ON named_namespace_claims BEGIN SELECT RAISE(ABORT,'immutable namespace claim'); END`);
    sql(`CREATE TABLE named_namespace_activity(
      namespace TEXT NOT NULL REFERENCES named_namespace_claims(id),
      source TEXT NOT NULL, PRIMARY KEY(namespace,source))`);
    sql(`CREATE TABLE namespace_spelling(
      id TEXT UNIQUE NOT NULL REFERENCES named_namespace_claims(id), raw TEXT NOT NULL,
      normalized TEXT PRIMARY KEY, skeleton TEXT NOT NULL)`);
    sql("CREATE INDEX namespace_active_skeleton ON namespace_spelling(skeleton)");
    sql("CREATE TABLE namespace_alias(normalized TEXT PRIMARY KEY, namespace TEXT NOT NULL, until_ms INTEGER NOT NULL)");
    if (old) {
      sql("INSERT INTO named_namespace_claims SELECT * FROM original_named_claims");
      sql("INSERT INTO named_namespace_activity SELECT * FROM original_named_activity");
      sql(`INSERT INTO namespace_spelling SELECT id,json_extract(claim,'$.event.raw'),normalized,skeleton
        FROM original_named_claims`);
    }
  });
}

export function initializeControl(sql) {
  sql(`CREATE TABLE IF NOT EXISTS namespace_eras(
    seq INTEGER PRIMARY KEY, namespace TEXT NOT NULL, prior TEXT NOT NULL, owner TEXT NOT NULL,
    era TEXT NOT NULL, reason TEXT NOT NULL, started INTEGER NOT NULL, UNIQUE(namespace,era))`);
  sql("CREATE INDEX IF NOT EXISTS namespace_era_latest ON namespace_eras(namespace,seq)");
  sql("CREATE TABLE IF NOT EXISTS namespace_freeze(namespace TEXT PRIMARY KEY, level TEXT NOT NULL)");
}

export function liveState(sql, namespace, root) {
  const current = sql("SELECT * FROM namespace_eras WHERE namespace=? ORDER BY seq DESC LIMIT 1", namespace)[0];
  const freeze = sql("SELECT level FROM namespace_freeze WHERE namespace=?", namespace)[0]?.level ?? "none";
  return { ...root, namespace, freeze, ...(current ? {
    owner: current.owner, era: current.era, started: current.started,
    claimClass: root.claimClass === "primary" ? "primary" : "standard",
  } : {}) };
}

export function catalogRoot(sql, namespace) {
  const primary = sql("SELECT actor,claim_id FROM primary_namespaces WHERE id=?", namespace)[0];
  if (primary) return liveState(sql, namespace, { owner: primary.actor, era: primary.claim_id,
    classification: "public", claimClass: "primary", raw: primary.actor, normalized: primary.actor });
  if (!sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='namespace_spelling'").length) return null;
  const named = sql(`SELECT n.actor,n.claim_id,n.classification,n.claim,s.raw,s.normalized
    FROM named_namespace_claims n LEFT JOIN namespace_spelling s ON s.id=n.id WHERE n.id=?`, namespace)[0];
  if (!named) return null;
  return liveState(sql, namespace, { owner: named.actor, era: named.claim_id, classification: named.classification,
    claimClass: JSON.parse(named.claim).event.claimClass, raw: named.raw, normalized: named.normalized });
}

// A permanent primary keeps resolving after a merge. Its historical signer
// no longer speaks for that account or acquires new claims through the alias.
export function activeAccount(sql, actor) {
  const row = sql("SELECT id FROM primary_namespaces WHERE actor=?", actor)[0];
  return !!row && catalogRoot(sql, row.id).owner === actor;
}
