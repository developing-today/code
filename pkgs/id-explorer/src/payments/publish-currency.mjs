// #32557. Called privately by the catalog which owns both registries.
// No client-supplied graph objects, name paths or signer appointments.
import { putChunkedPack, resolveGraphShard } from "../graph.mjs";
import { CHECKPOINT_RANK, CURRENCY_RANK, MAX_BINDINGS, resolveName } from "../graph-names.mjs";
import { NamespaceAuthority, publishPrimary } from "../namespace-registry.mjs";
import { CurrencyRegistry } from "./currency-registry.mjs";
import { currencyPath } from "./read-currency.mjs";
import { registeredPolicy } from "./registered-unit.mjs";
import { publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "currency-publication-unavailable");

export async function publishCurrency(storage, env, unit, limit = 8) {
  const registry = env.CURRENCY_REGISTRY;
  check(registry instanceof CurrencyRegistry && Number.isInteger(limit) && limit > 0 && limit <= 8);
  const policy = registeredPolicy(env, unit);
  const registration = registry.head(unit);
  check(publicKey(policy.operator) && policy.currency_id === registration?.id);
  const actor = "u-" + policy.operator, path = currencyPath(unit);
  const identity = await new NamespaceAuthority(storage).primary(actor);
  check(identity.genesis.id === registration.namespace);
  const { db } = resolveGraphShard(env, "names", { write: true });

  async function upload(id, at) {
    const object = registry.provenance(id);
    check(object?.id === id);
    const { file, bytes } = object;
    await putChunkedPack(db, env.GRAPH_BLOBS, {
      objects: new Map([[id, file]]), blobs: new Map([[file.hash, bytes]]),
    }, { actor, created: at });
  }
  // This also initializes a new graph shard before projecting the name.
  await upload(registration.id, registration.at);
  const primary = await publishPrimary(db, { primary: () => identity }, actor, registration.namespace, check);
  const latest = () => db.prepare(
    `SELECT target FROM graph_names WHERE namespace=? AND path=? AND rank='${CURRENCY_RANK}'
      ORDER BY seq DESC LIMIT 1`,
  ).bind(primary.id, path).first();
  let previous = (await latest())?.target ?? null;
  for (const event of registry.successors(unit, previous, limit)) {
    const { record, id } = event;
    check(record.unit === unit && record.namespace === primary.id &&
      (previous ? record.previous === previous : id === registration.id));
    if (previous) await upload(id, record.at);
    // Spend a regular name slot and advance exactly one signed link,
    // atomically. A concurrent publisher cannot hide a newer freeze.
    const saved = await db.prepare(
      `INSERT INTO graph_names(namespace,path,version,rank,target,created)
       SELECT ?1,?2,'','${CURRENCY_RANK}',?3,?4
       WHERE EXISTS(SELECT 1 FROM objects WHERE id=?3)
         AND (SELECT count(*) FROM graph_names WHERE namespace=?1 AND rank!='${CHECKPOINT_RANK}')<?5
         AND (SELECT target FROM graph_names WHERE namespace=?1 AND path=?2 AND rank='${CURRENCY_RANK}'
           ORDER BY seq DESC LIMIT 1) IS ?6 RETURNING target`,
    ).bind(primary.id, path, id, Date.now(), MAX_BINDINGS, previous).first();
    check((saved ?? await latest())?.target === id);
    previous = id;
  }
  const binding = await resolveName(db, actor + "/" + path, null, { check });
  check(binding.currencyRegistry === true && binding.namespaceId === primary.id &&
    binding.claimId === primary.claimId && binding.target === previous);
  return { binding, pending: registry.head(unit).head !== previous };
}
