// #32538. Rebuildable outbox over the signed, ordered journal. A single
// SQL cursor never holds a graph write or crypto promise across an await.
import { putChunkedPack, resolveGraphShard } from "../graph.mjs";
import { createRecording, recordingObject } from "./recording.mjs";
import { commitment, verifies } from "./signing.mjs";

function check(ok) {
  if (!ok) throw Error("Recording journal mismatch");
}

// Bound the number of rows and graph writes in one alarm. A crash after
// uploading but before recording the target repeats the same exact bytes.
const scanLimit = 64, publishLimit = 8;
const progress = "recording-position";

export function hasBacklog(ledger) {
  const position = ledger.load(progress);
  return Boolean(position?.anchor || (ledger.load("published")?.record.count ?? 0) > (position?.seq ?? 0));
}

export async function publishRecordings(ledger) {
  const latest = ledger.load("published");
  if (!latest || !hasBacklog(ledger)) return;
  const position = ledger.load(progress) ?? { seq: 0, hash: null };
  // Never switch a partially completed batch to a different checkpoint.
  const checkpoint = position.anchor ?? latest;
  const { record, signature } = checkpoint;
  check(record.unit === ledger.unit && record.authority === ledger.policy.authority &&
    record.operator === ledger.policy.operator && record.count >= position.seq &&
    await verifies(ledger.policy.authority, signature, "checkpoint", record));
  const { sql, storage } = ledger;
  const pending = [];
  let { seq, hash } = position;
  if (seq < record.count) {
    const rows = sql.exec(`SELECT seq,hash,event FROM ledger_log
      WHERE seq>? AND seq<=? ORDER BY seq LIMIT ?`, seq, record.count, scanLimit).toArray();
    check(rows.length > 0);
    for (const row of rows) {
      const event = JSON.parse(row.event), data = event.record;
      check(row.seq === seq + 1 && row.seq === data.seq && data.previous === hash &&
        data.unit === ledger.unit && data.authority === ledger.policy.authority &&
        event.hash === row.hash && commitment("entry", { record: data, signature: event.signature }) === row.hash);
      if (data.state === "settled") pending.push([row.seq, data.tx_id, row.hash]);
      seq = row.seq;
      hash = row.hash;
    }
    if (seq === record.count) check(hash === record.tip);
    storage.transactionSync(() => {
      for (const args of pending)
        sql.exec("INSERT INTO ledger_recordings(seq,tx_id,hash) VALUES(?,?,?)", ...args);
      ledger.save(progress, { seq, hash, anchor: checkpoint });
    });
  }
  // The signed tip authenticates the complete prefix before any of its
  // settlement links can become public. Check each selected event again.
  if (seq === record.count) {
    check(hash === record.tip);
    const rows = sql.exec(`SELECT seq,tx_id,hash FROM ledger_recordings
      WHERE target IS NULL AND seq<=? ORDER BY seq LIMIT ?`, seq, publishLimit + 1).toArray();
    for (const row of rows.slice(0, publishLimit)) {
      const settlement = JSON.parse(ledger.read("SELECT event FROM ledger_log WHERE seq=?", row.seq).event);
      check(row.hash === settlement.hash && row.tx_id === settlement.record.tx_id && row.seq === settlement.record.seq);
      const tx = ledger.transaction(row.tx_id), proposal = ledger.load("proposal:" + row.tx_id);
      // Per-transaction withholding is not enabled in the host. Never take
      // visibility settings from an app, a proposal or a caller token.
      const signed = await createRecording({ tx, proposal, settlement, checkpoint, secret: ledger.secret,
        policy: ledger.policy });
      const { id, file, bytes } = recordingObject(signed);
      const { db } = resolveGraphShard(ledger.env, "names", { write: true });
      await putChunkedPack(db, ledger.env.GRAPH_BLOBS, {
        objects: new Map([[id, file]]), blobs: new Map([[file.hash, bytes]]),
      }, { actor: "u-" + record.operator, created: tx.at });
      const published = ledger.read(`UPDATE ledger_recordings SET target=?
        WHERE seq=? AND tx_id=? AND hash=? AND target IS NULL RETURNING target`, id, row.seq, row.tx_id, row.hash);
      check(published?.target === id);
    }
    if (rows.length <= publishLimit) ledger.save(progress, { seq, hash });
  }
  if (hasBacklog(ledger)) await storage.setAlarm(Date.now() + 1000);
}
