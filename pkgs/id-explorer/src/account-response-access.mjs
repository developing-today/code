// A plea restriction is independent of login, network, account visibility
// and the right to report abuse. Only the signed admin writer changes it.
export function initializeResponseAccess(sql) {
  sql(`CREATE TABLE IF NOT EXISTS account_response_access(
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, subject TEXT NOT NULL,
    blocked INTEGER NOT NULL, actor TEXT NOT NULL, nonce TEXT NOT NULL,
    signed TEXT NOT NULL, UNIQUE(actor,nonce))`);
  sql("CREATE INDEX IF NOT EXISTS response_subject ON account_response_access(subject,seq)");
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_response_access_${op}
    BEFORE ${op} ON account_response_access BEGIN SELECT RAISE(ABORT,'immutable response access'); END`);
}

export function responseAccess(sql, actor) {
  const row = sql(`SELECT id,blocked FROM account_response_access WHERE subject=?
    ORDER BY seq DESC LIMIT 1`, actor)[0];
  return { prior: row?.id ?? null, blocked: !!row?.blocked };
}
