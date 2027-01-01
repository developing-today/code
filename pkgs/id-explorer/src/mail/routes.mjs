// The SMTP envelope alone selects a mailbox. Forwarded copies are hints,
// never evidence. The existing IMAP journal owns the original and its ID.
export const routes = Object.freeze([
  Object.freeze({ address: "dmca@developing.today", relay: "dmca-today@agents.security.cab" }),
  Object.freeze({ address: "dmca@developing-today.com", relay: "dmca-com@agents.security.cab" }),
]);

export function routedMailbox(to) {
  if (typeof to !== "string" || !/^[!-~]+$/.test(to)) return;
  return routes.find(row => row.relay === to.toLowerCase())?.address;
}

// A durable throttle survives isolate eviction. Cron never consults it.
export function reserveWake(sql, now) {
  sql.exec("CREATE TABLE IF NOT EXISTS mail_wake (slot INTEGER PRIMARY KEY CHECK(slot=1), at INTEGER NOT NULL)");
  return sql.exec(`INSERT INTO mail_wake(slot,at) VALUES(1,?)
    ON CONFLICT(slot) DO UPDATE SET at=excluded.at WHERE mail_wake.at<=excluded.at-30000
    RETURNING at`, now).toArray().length === 1;
}
