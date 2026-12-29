import { descriptor, digest } from "../../graph/pack.mjs";
import { CHECKPOINT_RANK } from "../graph-names.mjs";
import { putChunkedPack, resolveGraphShard } from "../graph.mjs";
import { operatorAuthority, publishPrimary } from "../namespace-registry.mjs";
import { commitment, verifies } from "./signing.mjs";

// Normal checkpoints are hourly. Reserve room for recovering a pending
// publication and catching up to a newer tip, independently per currency.
export const CHECKPOINTS_PER_HOUR = 4;

// Only this signed commitment leaves the sequencer. Never include a wallet,
// capability, private intent, signing secret, order or payment-method detail.
export async function publishCheckpoint(env, unit, checkpoint) {
  const { record, signature } = structuredClone(checkpoint);
  const trusted = Object.hasOwn(env.LEDGER_UNITS ?? {}, unit) && env.LEDGER_UNITS[unit];
  if (!trusted || !Number.isSafeInteger(record.count) || record.count < 1 ||
      record.unit !== unit || record.operator !== trusted.operator ||
      record.authority !== trusted.authority || !await verifies(trusted.authority, signature, "checkpoint", record))
    throw Error("Untrusted ledger checkpoint");
  const unitHash = commitment("unit", unit).split(".").at(-1);
  const path = "ledger/" + unitHash + "/" + record.count;
  const authority = operatorAuthority({ accountStore: env.STORE, unit, authorityKey: record.authority }, path);
  if (!authority) throw Error("Operator account authority unavailable");
  const actor = "u-" + record.operator;
  const identity = await authority.primary(actor);
  const { db } = resolveGraphShard(env, "names", { write: true });
  const bytes = new TextEncoder().encode(JSON.stringify({ record, signature }));
  const hash = digest(bytes);
  const file = { kind: "file", format: "record", label: "id.ledger/checkpoint/v1", hash,
    size: bytes.length, sources: [] };
  const target = descriptor(file);
  await putChunkedPack(db, env.GRAPH_BLOBS, {
    objects: new Map([[target, file]]), blobs: new Map([[hash, bytes]]),
  }, { actor, created: record.at });
  const check = (ok, reason) => { if (!ok) throw Error(reason); };
  const primary = await publishPrimary(db, { primary: () => identity }, actor, actor, check);
  // The signed timestamp remains in the object. Charge the actual time
  // of publication so a delayed or backdated record cannot evade the cap.
  // Check and spend atomically, also preventing a concurrent duplicate.
  const now = Date.now();
  const saved = await db.prepare(
    `INSERT INTO graph_names(namespace,path,version,rank,target,created)
     SELECT ?1,?2,'','${CHECKPOINT_RANK}',?3,?4
     WHERE EXISTS(SELECT 1 FROM objects WHERE id=?3)
       AND (SELECT count(*) FROM graph_names WHERE namespace=?1 AND rank='${CHECKPOINT_RANK}'
         AND substr(path,8,64)=?5 AND created>?6)<?7
     ON CONFLICT DO NOTHING RETURNING seq,target,created`,
  ).bind(primary.id, path, target, now, unitHash, now - 3_600_000, CHECKPOINTS_PER_HOUR).first();
  const row = saved ?? await db.prepare(
    `SELECT seq,target,created FROM graph_names WHERE namespace=? AND path=? AND rank='${CHECKPOINT_RANK}'`,
  ).bind(primary.id, path).first();
  check(row, "Ledger checkpoint publication budget exhausted");
  check(row.target === target, "Conflicting ledger checkpoint");
  return { name: actor + "/" + path, namespaceId: primary.id, claimId: primary.claimId, version: null, ...row };
}
