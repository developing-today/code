// Private catalog event ledger shared by the account and namespace writers.
import { canReadNamespace } from "./namespace-policy.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";

const graph = id => typeof id === "string" && stableId.test(id);
const time = at => Number.isSafeInteger(at) && at >= 0 && at <= Date.now();
function check(ok) {
  if (!ok) throw Error("notification-refused");
}

export function initializeEvents(sql) {
  sql(`CREATE TABLE IF NOT EXISTS notification_events(
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, ref TEXT NOT NULL, kind TEXT NOT NULL,
    classification TEXT NOT NULL, at INTEGER NOT NULL, actor TEXT, thread TEXT, chatroom TEXT, recipient TEXT)`);
  if (!sql("PRAGMA table_info(notification_events)").some(column => column.name === "recipient"))
    sql("ALTER TABLE notification_events ADD COLUMN recipient TEXT");
  sql("CREATE INDEX IF NOT EXISTS notification_recipient ON notification_events(recipient,seq)");
  sql("CREATE INDEX IF NOT EXISTS notification_event_source ON notification_events(ref)");
  sql("CREATE INDEX IF NOT EXISTS notification_event_kind ON notification_events(kind,seq)");
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_notifications_${op}
    BEFORE ${op} ON notification_events BEGIN SELECT RAISE(ABORT,'immutable notice'); END`);
}

export function record(sql, ref, kind, classification, at, actor = null, thread = null, chatroom = null,
  recipient = null) {
  check(graph(ref) && time(at) && canReadNamespace(classification, "private"));
  const id = graphRecord({ schema: "id.account.notice/v1", ref, kind }).id;
  const row = sql(`INSERT INTO notification_events(id,ref,kind,classification,at,actor,thread,chatroom,recipient)
    VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING RETURNING id`,
  id, ref, kind, classification, at, actor, thread, chatroom, recipient)[0];
  if (!row) {
    const prior = sql("SELECT * FROM notification_events WHERE id=?", id)[0];
    check(prior.ref === ref && prior.kind === kind && prior.classification === classification &&
      prior.at === at && prior.actor === actor && prior.thread === thread && prior.chatroom === chatroom &&
      prior.recipient === recipient);
  }
  return id;
}
