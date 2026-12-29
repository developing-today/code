import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { addresses, MailJournal } from "../src/mail/journal.mjs";
import { evidenceStream } from "../src/mail/retention.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";
import { fixture } from "./takedown-fixture.mjs";

function database(t) {
  const db = new DatabaseSync(":memory:");
  t.after(() => db.close());
  return {
    sql: { exec(query, ...args) { return { toArray: () => db.prepare(query).all(...args) }; } },
    transactionSync(fn) {
      db.exec("BEGIN");
      try { const result = fn(); db.exec("COMMIT"); return result; }
      catch (e) { db.exec("ROLLBACK"); throw e; }
    },
  };
}
function bucket() {
  const rows = new Map();
  return {
    rows, head: key => rows.has(key) && {size: rows.get(key).length},
    async put(key, bytes, options) {
      assert.equal(options.onlyIf.etagDoesNotMatch, "*");
      assert.equal(options.httpMetadata.contentType, "application/octet-stream");
      assert.equal(rows.has(key), false);
      rows.set(key, Uint8Array.from(bytes));
    },
    get(key) {
      const bytes = rows.get(key);
      return bytes && { size: bytes.length, arrayBuffer: () => bytes.slice().buffer };
    },
  };
}
const raw = Buffer.from("To: other@example.test\r\nMessage-ID: <repeated@example.test>\r\n" +
  "Content-Type: multipart/mixed; boundary=abc\r\n\r\n--abc\r\nContent-Type: text/plain\r\n\r\npublic submission\r\n" +
  "--abc\r\nContent-Type: application/pdf\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC/w==\r\n--abc--\r\n");
const source = (bytes = raw, missing = new Set()) => ({
  read(folder, validity, uid) {
    if (missing.has(uid)) throw Error("interrupted");
    return { size: bytes.length, stream: new ReadableStream({ start(c) {
      for (let n = 0; n < bytes.length; n += 170099) c.enqueue(bytes.subarray(n, n + 170099));
      c.close();
    } }) };
  },
});
const page = (uids, through, validity = 7, reset = false) => ({ validity, through, uids, reset });
const now = () => Date.now() - 60000;
const ack = ({ ref, kind }) => graphRecord({ schema: "id.account.notice/v1", ref, kind }).id;
const allow = () => true;

test("model: every sparse UID receipt subset advances only the durable prefix, then replay fills gaps", async t => {
  for (let mask = 0; mask < 8; mask++) {
    const uids = [12, 15, 20];
    const missing = new Set(uids.filter((n, i) => !(mask & (1 << i))));
    const stores = [bucket(), bucket()], storage = database(t);
    const journal = new MailJournal(storage, addresses[0], "fixed");
    journal.discover(journal.position("INBOX"), page(uids, 25), now());
    await journal.archive(source(raw, missing), stores, now);
    const stop = uids.findIndex(uid => missing.has(uid));
    assert.equal(journal.position("INBOX").acknowledged, stop < 0 ? 25 : uids[stop - 1] ?? 0);
    assert.equal(journal.status().pending, 3 - missing.size);
    assert.equal(journal.status().unretained, missing.size);
    const resumed = new MailJournal(storage, addresses[0], "fixed");
    await resumed.archive(source(), stores, Date.now);
    assert.equal(resumed.position("INBOX").acknowledged, 25);
    assert.equal(await resumed.deliver(ack, Date.now), 3);
    assert.equal(await resumed.deliver(ack, Date.now), 0);
    assert.throws(() => resumed.discover(resumed.position("INBOX"), page([28, 27], 30), now()));
    assert.equal(resumed.position("INBOX").scanned, 25);
  }
});

test("oracle: a failed backup, divergent retry or transaction abort never emits a receipt", async t => {
  const stores = [bucket(), bucket()], storage = database(t);
  const journal = new MailJournal(storage, addresses[1], "mailbox");
  journal.discover(journal.position("INBOX"), page([1], 1), now());
  let clock = now();
  const put = stores[1].put;
  stores[1].put = async () => { throw Error("backup unavailable"); };
  await journal.archive(source(), stores, () => clock);
  assert.equal(journal.status().pending, 0);
  assert.equal(journal.position("INBOX").acknowledged, 0);
  stores[1].put = put;
  clock += 31000;
  await journal.archive(source(Buffer.from("changed")), stores, () => clock);
  assert.equal(journal.status().pending, 0);
  assert.equal(stores[1].rows.size, 0);
  clock += 61000;
  journal.sql("CREATE TRIGGER outage BEFORE INSERT ON outbox BEGIN SELECT RAISE(ABORT,'offline'); END");
  await journal.archive(source(), stores, () => clock);
  assert.equal(journal.sql("SELECT * FROM priority").length, 0);
  assert.equal(journal.position("INBOX").acknowledged, 0);
  journal.sql("DROP TRIGGER outage");
  clock += 121000;
  await journal.archive(source(), stores, () => clock);
  assert.equal(journal.status().pending, 1);
  const row = journal.sql("SELECT * FROM priority")[0];
  assert.equal(row.parts, 2);
  const restored = await evidenceStream(stores[1], row, null, allow, allow);
  assert.equal(restored.headers.get("content-disposition"), "attachment");
  assert.deepEqual(Buffer.from(await restored.arrayBuffer()), raw);
  const file = await evidenceStream(stores[1], row, 1, allow, allow);
  assert.deepEqual([...new Uint8Array(await file.arrayBuffer())], [0,1,2,255]);
  await assert.rejects(evidenceStream(stores[1], row, null, () => false, allow));
  await assert.rejects(evidenceStream(stores[1], row, null, allow, () => false));
  assert.equal(await journal.deliver(() => "bogus", () => clock), 0);
  assert.equal(journal.status().pending, 1);
  assert.equal(await journal.deliver(ack, () => clock + 31000), 1);
});

test("oracle: partial extraction never drops a large or malformed submission, revocation stops later blocks", async t => {
  const stores = [bucket(), bucket()];
  const journal = new MailJournal(database(t), addresses[1], "private");
  const large = Buffer.alloc((4 << 20) + 1234, 42);
  for (const [n, bytes] of [large, Buffer.from("bad mime"), Buffer.alloc(0)].entries()) {
    journal.discover(journal.position("INBOX"), page([n + 1], n + 1), now());
    await journal.archive(source(bytes), stores, now);
  }
  assert.equal(journal.status().manual, 3);
  assert.equal(await journal.deliver(ack, now), 3);
  const row = journal.sql("SELECT * FROM priority WHERE bytes=?", large.length)[0];
  let permitted = true;
  const stream = await evidenceStream(stores[0], row, null, () => permitted, allow);
  const reader = stream.body.getReader();
  assert.equal((await reader.read()).value.byteLength, 4 << 20);
  permitted = false;
  await assert.rejects(reader.read());
  const key = [...stores[0].rows.keys()].find(key => key.endsWith("raw/1"));
  stores[0].rows.get(key)[0] ^= 1;
  await assert.rejects((await evidenceStream(stores[0], row, null, allow, allow)).arrayBuffer());
  assert.deepEqual(Buffer.from(await (await evidenceStream(stores[1], row, null, allow, allow)).arrayBuffer()), large);
});

test("workerd: each real retained envelope is visible exactly once to PM and ID despite a lost reply", async t => {
  // Oracle: identical raw mail, including Message-ID and an unrelated To:
  // header, yields distinct records per actual delivery, folder and UID era.
  const { send, operator, client, login, a } = await fixture(t, { accountHost: true, sharedReview: true, mail: true });
  const reviewer = await login(operator.keys, "https://pm.test");
  const stores = [bucket(), bucket()];
  const refs = new Set();
  const notify = async receipt => {
    refs.add(receipt.ref);
    return (await send(operator, "mail-deliver", receipt)).id;
  };
  for (const address of addresses) {
    const journal = new MailJournal(database(t), address, "account");
    for (const folder of ["INBOX", "Junk"]) {
      journal.discover(journal.position(folder), page([1, 3], 3), now());
      await journal.archive(source(), stores, now);
      journal.discover(journal.position(folder), page([1], 1, 8, true), now());
      await journal.archive(source(), stores, now);
    }
    assert.equal(journal.status().resets, 2);
    await journal.deliver(async event => { await notify(event); throw Error("lost acknowledgement"); }, now);
    assert.equal(journal.status().pending, 6);
    assert.equal(await journal.deliver(notify, Date.now), 6);
    assert.equal(journal.status().pending, 0);
  }
  const inbox = (who, op, site) => client(who, site).call("notifications", { op, owner: who.actor });
  const items = await inbox(operator, "priority");
  assert.equal(items.length, 12);
  assert.deepEqual(new Set(items.map(e => e.ref)), refs);
  assert.ok(items.every(e => e.kind === "dmca-email" && e.destination === "priority"));
  assert.deepEqual(items, await inbox(reviewer, "inbox", "https://pm.test"));
  assert.deepEqual(await inbox(a, "inbox"), []);
  assert.doesNotMatch(JSON.stringify(items), /submission|example|mailbox|address|Junk|INBOX/);
  assert.deepEqual(await send(operator, "model"), { count: 0, freezes: 0 });
});

test("lost journal restores the first observed time even with only the independent backup", async t => {
  // Oracle: the original receipt is stable across an index loss and an R2 restore.
  const stores = [bucket(),bucket()];
  const replay = async when => {
    const journal = new MailJournal(database(t), addresses[1], "mailbox");
    journal.discover(journal.position("INBOX"), page([1],1), when);
    const batch = await journal.archive(source(),stores,Date.now);
    assert.equal(batch.retained,1);
    return journal.sql("SELECT * FROM priority")[0];
  };
  const first = await replay(now());
  stores[0].rows.clear();
  const again = await replay(Date.now());
  assert.deepEqual(first,again);
  assert.deepEqual(stores[0].rows,stores[1].rows);
});

test("a connection loss does not charge unattempted mail for retries, reset resolution is generation specific", async t => {
  // Oracle: a ready successor is retained immediately even when its predecessor stalled.
  const journal = new MailJournal(database(t),addresses[0],"test");
  const stores = [bucket(),bucket()];
  journal.discover(journal.position("INBOX"),page([1,2],2),now());
  const interrupted = { ...source(raw,new Set([1])), closed: () => true };
  assert.deepEqual(await journal.archive(interrupted,stores,now),{retained:0,failed:1});
  assert.equal((await journal.archive(source(),stores,now)).retained,1);
  assert.equal(journal.position("INBOX").acknowledged,0);
  await journal.archive(source(),stores,Date.now);
  journal.discover(journal.position("INBOX"),page([1],1,8,true),now());
  const resolution = validity => journal.reconcile([{folder:"INBOX",validity,review:"review-evidence"}]);
  resolution(8);
  assert.equal(journal.status().resets,1);
  await journal.archive(source(),stores,Date.now);
  resolution(7);
  assert.equal(journal.status().resets,1);
  resolution(8);
  assert.equal(journal.status().resets,0);
  assert.equal(journal.sql("SELECT count(*) AS n FROM priority WHERE ambiguous=1")[0].n,1);
});


test("oracle: do not release the cursor for a partially scanned UID generation", async t => {
  const j = new MailJournal(database(t), addresses[0], "inbox");
  const stores = [bucket(),bucket()];
  const review = [{folder:"INBOX",validity:8,review:"review-record"}];
  j.discover(j.position("INBOX"),page([],1),now());
  j.discover(j.position("INBOX"),{...page([1],128,8,true),more:true},now());
  await j.archive(source(),stores,now);
  j.reconcile(review);
  assert.equal(j.position("INBOX").acknowledged,0);
  assert.equal(j.status().resets,1);
  j.discover(j.position("INBOX"),page([150],150,8),now());
  j.reconcile(review);
  assert.equal(j.status().resets,1);
  await j.archive(source(),stores,now);
  assert.equal(j.position("INBOX").acknowledged,0);
  j.reconcile(review);
  assert.equal(j.position("INBOX").acknowledged,150);
  assert.equal(j.status().resets,0);
  assert.equal(await j.deliver(ack,now),2);
});

test("oracle: a silent catalog cannot hold the mailbox indefinitely or consume its pending delivery", async t => {
  const j = new MailJournal(database(t), addresses[0], "inbox");
  j.discover(j.position("INBOX"),page([1],1),now());
  await j.archive(source(),[bucket(),bucket()],now);
  let aborted = false;
  const stuck = (_, signal) => new Promise(() => signal.addEventListener("abort", () => { aborted = true; }));
  assert.equal(await j.deliver(stuck,now,1,50),0);
  assert.equal(aborted,true);
  assert.equal(j.status().pending,1);
  assert.equal(await j.deliver(ack,Date.now),1);
  assert.equal(j.status().pending,0);
});

test("oracle: a conflicting spool cannot create an immutable key when restoring from backup", async t => {
  const stores = [bucket(),bucket()];
  async function run(bytes) {
    const j = new MailJournal(database(t), addresses[0], "inbox");
    j.discover(j.position("INBOX"),page([1],1),now());
    return j.archive(source(bytes),stores,now);
  }
  assert.equal((await run(raw)).retained,1);
  stores[0].rows.clear();
  assert.equal((await run(Buffer.from("wrong"))).failed,1);
  assert.equal(stores[0].rows.size,0);
  assert.equal((await run(raw)).retained,1);
  assert.deepEqual(stores[0].rows,stores[1].rows);
});

test("oracle: a reviewed backup restores the original and notice without a spool, journal or catalog", async t => {
  const stores = [bucket(),bucket()];
  const open = (address = addresses[0]) => new MailJournal(database(t),address,"dedicated");
  const first = open();
  first.discover(first.position("INBOX"),page([3],5),now());
  await first.archive(source(),stores,now);
  const row = first.sql("SELECT * FROM priority")[0];
  const request = {ref:row.ref,digest:row.digest,review:"restore-review"};
  const notices = [];
  const issue = r => { notices.push(r); return ack(r); };
  await first.deliver(issue,Date.now);
  stores[0].rows.clear();
  const fresh = open();
  await assert.rejects(open(addresses[1]).restore(stores,request,Date.now));
  await assert.rejects(fresh.restore(stores,{...request,digest:"a".repeat(64)},Date.now));
  assert.equal(stores[0].rows.size,0);
  const attachment = [...stores[1].rows.keys()].find(k=>k.endsWith("parts/v1/1"));
  stores[1].rows.get(attachment)[0] ^= 1;
  await assert.rejects(fresh.restore(stores,request,Date.now));
  assert.equal(fresh.status().pending,0);
  stores[1].rows.get(attachment)[0] ^= 1;
  assert.equal(await fresh.restore(stores,request,Date.now),true);
  assert.deepEqual(stores[0].rows,stores[1].rows);
  assert.deepEqual(fresh.sql("SELECT * FROM priority")[0],row);
  assert.equal(fresh.position("INBOX").acknowledged,0);
  assert.equal(await fresh.deliver(issue,Date.now),1);
  assert.deepEqual(notices[1],notices[0]);
  assert.equal(await fresh.restore(stores,request,Date.now),false);
  fresh.discover(fresh.position("INBOX"),page([3],5),Date.now());
  assert.equal(fresh.position("INBOX").acknowledged,5);
  assert.equal(fresh.status().unretained,0);
  assert.equal(await fresh.deliver(issue,Date.now),0);
  assert.equal(await fresh.restore(stores,{...request,review:"restore-again"},Date.now),true);
  assert.equal(await fresh.deliver(issue,Date.now),1);
  assert.deepEqual(notices[2],notices[0]);
});
