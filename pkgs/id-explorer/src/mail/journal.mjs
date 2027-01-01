import { graphRecord, stableId } from "../namespace-registry.mjs";
import { retain, restoreEvidence } from "./retention.mjs";
import { routes } from "./routes.mjs";

export const addresses = Object.freeze(routes.map(route => route.address));
export const valid = ok => { if (!ok) throw Error("Mailbox unavailable"); };
const uid = n => Number.isInteger(n) && n > 0 && n <= 0xffffffff;

// One durable journal per dedicated mailbox. Discovery and acknowledgement
// are distinct so an interrupted or missing source cannot hide later mail.
export class MailJournal {
  constructor(storage, address, mailbox) {
    valid(addresses.includes(address) && typeof mailbox === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(mailbox));
    this.address = address;
    this.mailbox = mailbox;
    const sql = this.sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
    this.atomic = fn => storage.transactionSync(fn);
    sql("CREATE TABLE IF NOT EXISTS source (slot INTEGER PRIMARY KEY,address TEXT,mailbox TEXT,turn INTEGER)");
    sql("INSERT OR IGNORE INTO source VALUES (1,?,?,0)", address, mailbox);
    valid(sql("SELECT 1 FROM source WHERE slot=1 AND address=? AND mailbox=?", address, mailbox).length);
    sql(`CREATE TABLE IF NOT EXISTS folders (folder TEXT PRIMARY KEY, validity INTEGER,
      scanned INTEGER, acknowledged INTEGER, reset INTEGER, complete INTEGER)`);
    sql(`CREATE TABLE IF NOT EXISTS discovered (ref TEXT PRIMARY KEY, folder TEXT, validity INTEGER,
      uid INTEGER, at INTEGER, attempts INTEGER DEFAULT 0, retry INTEGER DEFAULT 0,
      UNIQUE(folder,validity,uid))`);
    sql("CREATE INDEX IF NOT EXISTS mail_ready ON discovered(retry,at)");
    sql(`CREATE TABLE IF NOT EXISTS priority (ref TEXT PRIMARY KEY, at INTEGER, digest TEXT, size INTEGER,
      bytes INTEGER, parts INTEGER, extraction TEXT, ambiguous INTEGER)`);
    sql("CREATE TABLE IF NOT EXISTS restores (ref TEXT, review TEXT, digest TEXT, at INTEGER, PRIMARY KEY(ref,review))");
    sql("CREATE TABLE IF NOT EXISTS reconciliations (folder TEXT, validity INTEGER, review TEXT, PRIMARY KEY(folder,validity))");
    sql("CREATE INDEX IF NOT EXISTS mail_time ON priority(at,ref)");
    sql(`CREATE TABLE IF NOT EXISTS outbox (ref TEXT PRIMARY KEY, attempts INTEGER DEFAULT 0,
      retry INTEGER DEFAULT 0, notice TEXT)`);
    sql("CREATE INDEX IF NOT EXISTS mail_retry ON outbox(notice,retry)");
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS keep_priority_` + op +
      " BEFORE " + op + " ON priority BEGIN SELECT RAISE(ABORT,'immutable mail'); END");
  }

  position(folder) {
    return this.sql("SELECT * FROM folders WHERE folder=?", folder)[0] ??
      { folder, validity: 0, scanned: 0, acknowledged: 0, reset: 0, complete: 0 };
  }

  // A UID is not necessarily consecutive. Never infer discovery from the
  // mailbox count, an unsolicited arrival, or a partial SEARCH response.
  discover(before, page, at) {
    const { folder } = before;
    const { uids, validity, through, reset, more = false } = page;
    valid(typeof more === "boolean");
    const start = reset ? 0 : before.scanned;
    valid(uid(validity) && reset === Boolean(before.validity && before.validity !== validity) &&
      Number.isInteger(through) && through <= 0xffffffff && through >= start && through - start <= 256 &&
      Array.isArray(uids) && uids.every((n, i) => uid(n) && n <= through && n > (i ? uids[i - 1] : start)));
    this.atomic(() => {
      const current = this.position(folder);
      valid(current.validity === before.validity && current.scanned === before.scanned);
      this.sql(`INSERT OR REPLACE INTO folders VALUES (?,?,?,?,?,?)`, folder, validity, through,
        reset ? 0 : current.acknowledged, reset ? 1 : current.reset, Number(!more));
      for (const n of uids) {
        const ref = graphRecord({ schema: "id.mail.delivery/v1", address: this.address, mailbox: this.mailbox,
          folder, validity, uid: n }).id;
        this.sql("INSERT OR IGNORE INTO discovered(ref,folder,validity,uid,at,retry) VALUES(?,?,?,?,?,?)",
          ref, folder, validity, n, at, at);
      }
      this.advance(folder);
    });
  }

  reconcile(receipts = []) {
    for (const { folder, validity, review } of receipts) {
      valid(typeof folder === "string" && uid(validity) && typeof review === "string" &&
        /^[a-zA-Z0-9_-]{12,128}$/.test(review));
      const active = this.position(folder);
      if (!active.reset || !active.complete || active.validity !== validity) continue;
      if (this.sql("SELECT 1 FROM discovered WHERE folder=? AND validity=? AND retry>=0 LIMIT 1",
        folder, validity).length) continue;
      this.atomic(() => {
        this.sql("INSERT OR IGNORE INTO reconciliations VALUES(?,?,?)", folder, validity, review);
        this.sql("UPDATE folders SET reset=0 WHERE folder=? AND validity=?", folder, validity);
        this.advance(folder);
      });
    }
  }

  advance(folder) {
    const position = this.position(folder);
    // A new generation's messages remain visible while its cursor waits
    // for the complete rescan and an explicit generation-specific review.
    if (position.reset) return;
    const gap = this.sql(`SELECT MIN(d.uid) AS n FROM discovered d LEFT JOIN priority p ON d.ref=p.ref
      WHERE d.folder=? AND d.validity=? AND d.uid>? AND p.ref IS NULL`, folder, position.validity, position.acknowledged)[0].n;
    // Conservative watermark at the last actual delivery if a later one is missing.
    const through = gap === null ? position.scanned : this.sql(`SELECT MAX(uid) AS n FROM discovered
      WHERE folder=? AND validity=? AND uid<?`, folder, position.validity, gap)[0].n ?? 0;
    this.sql("UPDATE folders SET acknowledged=max(acknowledged,?) WHERE folder=?", through, folder);
  }

  // The manifest has been checked on both stores before this transaction.
  // Existing items can only match the exact original immutable manifest.
  commit(ref, folder, item, now) {
    this.sql("INSERT OR IGNORE INTO priority VALUES(?,?,?,?,?,?,?,?)",
      ref, item.at, item.digest, item.size, item.bytes, item.parts, item.extraction, Number(item.ambiguous));
    valid(this.sql("SELECT 1 FROM priority WHERE ref=? AND digest=? AND at=?",ref,item.digest,item.at).length);
    this.sql("UPDATE discovered SET retry=-1 WHERE ref=?", ref);
    this.sql(`INSERT INTO outbox(ref,retry) VALUES(?,?) ON CONFLICT(ref) DO UPDATE
      SET retry=excluded.retry, notice=NULL, attempts=0`, ref, now());
    this.advance(folder);
  }

  async restore(stores, request, now) {
    const { ref, digest, review } = request;
    valid(typeof ref === "string" && stableId.test(ref) && typeof digest === "string" &&
      /^[a-f0-9]{64}$/.test(digest) && typeof review === "string" && /^[a-zA-Z0-9_-]{12,128}$/.test(review));
    const done = this.sql("SELECT digest FROM restores WHERE ref=? AND review=?",ref,review)[0];
    if (done) {
      valid(done.digest === digest);
      return false;
    }
    const item = await restoreEvidence(stores, request, data => {
      const { address, mailbox, folder, validity, uid: n } = data;
      return address === this.address && mailbox === this.mailbox && typeof folder === "string" &&
        uid(validity) && uid(n) && graphRecord({ schema: "id.mail.delivery/v1", address, mailbox,
          folder, validity, uid:n }).id === ref;
    });
    this.atomic(() => {
      const { folder, validity, uid: n, at } = item;
      this.sql("INSERT OR IGNORE INTO discovered(ref,folder,validity,uid,at,retry) VALUES(?,?,?,?,?,-1)",
        ref,folder,validity,n,at);
      valid(this.sql("SELECT 1 FROM discovered WHERE ref=? AND folder=? AND validity=? AND uid=?",
        ref,folder,validity,n).length);
      this.commit(ref,folder,item,now);
      this.sql("INSERT INTO restores VALUES(?,?,?,?)",ref,review,digest,now());
    });
    return true;
  }

  async archive(box, stores, now, limit = 8) {
    const rows = this.sql(`SELECT d.*,f.reset FROM discovered d JOIN folders f ON f.folder=d.folder
      AND f.validity=d.validity LEFT JOIN priority p ON p.ref=d.ref
      WHERE p.ref IS NULL AND d.retry BETWEEN 0 AND ? ORDER BY d.retry,d.at,d.uid LIMIT ?`, now(), limit);
    let failed = 0, retained = 0;
    for (const { ref, folder, validity, uid, at, attempts, reset } of rows) {
      try {
        const message = await box.read(folder, validity, uid);
        const item = await retain(stores, { ref, address: this.address, mailbox: this.mailbox,
          folder, validity, uid, at, ambiguous: Boolean(reset) }, message);
        this.atomic(() => {
          valid(this.position(folder).validity === validity);
          this.commit(ref,folder,item,now);
        });
        retained++;
      } catch {
        failed++;
        this.retry("discovered", ref, attempts, now());
        if (box.closed?.()) break; // No backoff for unrelated mail after a disconnect.
      }
    }
    return { retained, failed };
  }

  retry(table, ref, attempts, at) {
    valid(table === "outbox" || table === "discovered");
    const retry = at + 30000 * 2 ** Math.min(attempts, 6);
    this.sql("UPDATE " + table + " SET attempts=attempts+1,retry=? WHERE ref=?", retry, ref);
  }

  async deliver(notify, now, limit = 32, budget = 15000) {
    const deadline = Date.now() + budget;
    const rows = this.sql(`SELECT o.ref,p.at,o.attempts FROM outbox o JOIN priority p ON o.ref=p.ref
      WHERE o.notice IS NULL AND o.retry<=? ORDER BY o.retry,p.at,o.ref LIMIT ?`, now(), limit);
    let sent = 0;
    for (const { ref, at, attempts } of rows) {
      const left = deadline - Date.now();
      if (left <= 0) break;
      const controller = new AbortController();
      let timer;
      try {
        const kind = "dmca-email";
        const timeout = new Promise((_, reject) => {
          timer = setTimeout(() => {
            controller.abort();
            reject(Error("Unconfirmed mail receipt"));
          }, Math.min(5000, left));
        });
        const id = await Promise.race([timeout,
          notify({ ref, at, source: "retained-delivery", kind, classification: "private" }, controller.signal)]);
        valid(id === graphRecord({ schema: "id.account.notice/v1", ref, kind }).id);
        this.sql("UPDATE outbox SET notice=? WHERE ref=? AND notice IS NULL", id, ref);
        sent++;
      } catch {
        this.retry("outbox", ref, attempts, now());
      } finally {
        clearTimeout(timer);
      }
    }
    return sent;
  }

  status() {
    const count = query => this.sql(query)[0].n;
    return {
      pending: count("SELECT count(*) AS n FROM outbox WHERE notice IS NULL"),
      unretained: count("SELECT count(*) AS n FROM discovered WHERE retry>=0"),
      resets: count("SELECT count(*) AS n FROM folders WHERE reset=1"),
      manual: count("SELECT count(*) AS n FROM priority WHERE extraction='manual'"),
    };
  }
}
