import { descriptor, digest } from "../../graph/pack.mjs";
import { bindName } from "../graph-names.mjs";
import { putChunkedPack, resolveGraphShard } from "../graph.mjs";
import { commitment, verifies } from "./signing.mjs";

// Only this signed commitment leaves the sequencer. Never include a wallet,
// capability, private intent, signing secret, order or payment-method detail.
export async function publishCheckpoint(env, unit, checkpoint) {
  const { record, signature } = checkpoint;
  const trusted = env.LEDGER_UNITS?.[unit];
  if (!trusted || record.unit !== unit || record.operator !== trusted.operator ||
      record.authority !== trusted.authority || !await verifies(trusted.authority, signature, "checkpoint", record))
    throw Error("Untrusted ledger checkpoint");
  const { db } = resolveGraphShard(env, "names", { write: true });
  const bytes = new TextEncoder().encode(JSON.stringify({ record, signature }));
  const hash = digest(bytes);
  const file = { kind: "file", format: "record", label: "id.ledger/checkpoint/v1", hash,
    size: bytes.length, sources: [] };
  const target = descriptor(file);
  const actor = "u-" + record.operator;
  await putChunkedPack(db, env.GRAPH_BLOBS, {
    objects: new Map([[target, file]]), blobs: new Map([[hash, bytes]]),
  }, { actor, created: record.at });
  // The graph namespace grammar accepts a 64-byte lowercase component.
  const path = commitment("unit", record.unit).split(".").at(-1);
  const name = actor + "/ledger/" + path + "/" + record.count;
  return bindName(db, { name, target }, actor, record.at, {
    accountStore: env.STORE, unit, authorityKey: record.authority,
    check(ok, reason) { if (!ok) throw Error(reason); },
    exists: async id => Boolean(await db.prepare("SELECT 1 FROM objects WHERE id=?").bind(id).first()),
  });
}
