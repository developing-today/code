// #32539. These private signed objects attest a purchase, never the
// classification or availability of the bytes. The content host applies
// its own visibility, provenance and closure checks on every use.
import { descriptor, digest } from "../../graph/pack.mjs";
import { isEscrowAudit } from "./escrow-audit.mjs";
import { isMarketOrder } from "./market-orders.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const schema = "id.market.entitlement/v1", delivery = "id.market.delivery/v1";
const graphId = id => typeof id === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id);
const check = ok => requireLedger(ok, "bad-market-entitlement");
const same = (a, b) => commitment("market-proof", a) === commitment("market-proof", b);
const utf8 = new TextEncoder();

function pack(record, signature) {
  const bytes = utf8.encode(JSON.stringify({ record, signature }));
  const sources = record.schema === delivery ? [record.order, ...record.ids] :
    [record.order, record.listing, record.terms, record.object].filter(Boolean);
  const file = { kind: "file", format: "record", label: record.schema, hash: digest(bytes), size: bytes.length,
    sources: [...new Set(sources)].sort() };
  return { id: descriptor(file), file, bytes };
}

function unpack(graph) {
  const { id, file, bytes } = graph;
  check(graphId(id) && bytes instanceof Uint8Array && bytes.length <= 32_768 &&
    descriptor(file) === id && digest(bytes) === file.hash && bytes.length === file.size);
  const { record, signature } = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  check(pack(record, signature).id === id);
  return { record, signature };
}

// A portable signature proves origin. Current authorization additionally
// requires the stored delivery, signed payment and live policy below.
export async function verifyMarketEntitlement(graph, expected) {
  const { record, signature } = unpack(graph);
  const fields = ["schema", "operator", "authority", "order", "namespace", "listing", "terms", "buyer",
    "seller", "object", "good", "grant", "transferable", "unit", "currency_id", "tx_id", "digest", "at"];
  check(Object.keys(record).length === fields.length && fields.every(key => Object.hasOwn(record, key)) &&
    record.schema === schema && record.operator === expected.operator && record.authority === expected.authority &&
    publicKey(record.operator) && publicKey(record.authority) && publicKey(record.buyer) && publicKey(record.seller) &&
    record.buyer !== record.seller && identifier(record.unit) && Number.isSafeInteger(record.at) && record.at >= 0 &&
    [record.order, record.namespace, record.terms, record.currency_id, record.tx_id, record.digest].every(graphId) &&
    (graphId(record.listing) || record.listing === null) && typeof record.transferable === "boolean");
  if (record.grant === "receipt") check(identifier(record.good) && record.object === null && !record.transferable);
  else check(record.grant === "use" && graphId(record.object) && record.good === null);
  for (const key of Object.keys(expected)) check(fields.includes(key) && record[key] === expected[key]);
  check(await verifies(record.operator, signature, "market-entitlement", record));
  return Object.freeze(record);
}

function target(order) {
  if (order.fulfilment === "instant-digital") {
    check(["funded", "delivered", "completed"].includes(order.state) && graphId(order.funding) &&
      (order.state !== "completed" || order.settlement === order.funding));
    return order.funding;
  }
  // A funding hold is not payment to the seller.
  check(order.state === "completed" && graphId(order.delivery) &&
    graphId(order.settlement) && order.settlement !== order.funding);
  return order.settlement;
}

function amounts(order, result, hold) {
  const { id, buyer, seller, amount, fee, fees, purpose } = order;
  const listing = order.listing === null ? null : order.listing_id;
  check(same(result.market, { order: id, listing, buyer, seller, amount, fee, fees, purpose }));
  const cost = amountOf(amount), charge = amountOf(fee, true);
  check(Number.isInteger(fees.bps) && fees.bps >= 0 && fees.bps <= 10_000 &&
    charge === cost * BigInt(fees.bps) / 10_000n + amountOf(fees.flat, true) && charge <= cost);
  const instant = order.fulfilment === "instant-digital";
  if (hold) {
    // A single final posting can be only the last fraction of the
    // purchase. The authenticated replay checked each posting and fee.
    check(!instant && same(result.market, hold.market) && result.escrow?.agreement === hold.agreement &&
      hold.state === "closed" && hold.settlement === result.tx_id && hold.released === amount &&
      hold.refunded === "0" && hold.entries.at(-1).digest === commitment("outputs", result));
    return;
  }
  check(!result.escrow);
  const kind = instant ? "marketplace-order" : "release";
  check(same(result.outputs, [
    { kind, account: instant ? buyer : "escrow", balance: instant ? "available" : "held", amount: "-" + amount },
    { kind, account: seller, balance: "available", amount: String(cost - charge) },
    { kind: "fee", account: "fees", balance: "available", amount: fee },
  ]));
}

function grantRecord(order, proof, currency, operator, object) {
  const { record } = proof;
  return Object.freeze({ schema, operator, authority: record.authority, order: order.id,
    namespace: order.namespace, listing: order.listing === null ? null : order.listing_id, terms: order.terms,
    buyer: order.buyer, seller: order.seller, object, good: order.good,
    grant: object === null ? "receipt" : "use",
    transferable: object !== null && currency.kind !== "provisional" && currency.transferable === true,
    unit: order.unit, currency_id: currency.id, tx_id: record.tx_id, digest: proof.digest, at: record.at });
}

function deliveryRecord(order, tx_id, operator, ids) {
  return Object.freeze({ schema: delivery, order, tx_id, operator, ids: Object.freeze(ids) });
}

export class MarketEntitlements {
  #storage; #orders; #registry; #authority; #operator; #sign; #lookup; #revoked; #eligible; #escrow;

  constructor(storage, { orders, registry, operator, authority, sign, lookup, revoked, eligible, escrow }) {
    check(publicKey(operator) && (publicKey(authority) || typeof authority === "function") &&
      [sign, lookup, revoked, eligible].every(fn => typeof fn === "function"));
    this.#storage = storage;
    this.#orders = orders;
    this.#registry = registry;
    this.#operator = operator;
    this.#authority = typeof authority === "function" ? authority : () => authority;
    this.#sign = sign;
    this.#lookup = lookup;
    this.#revoked = revoked;
    this.#eligible = eligible;
    this.#escrow = escrow;
    this.#sql(`CREATE TABLE IF NOT EXISTS market_deliveries(
      id TEXT PRIMARY KEY, order_id TEXT NOT NULL UNIQUE, tx_id TEXT NOT NULL UNIQUE, data TEXT NOT NULL)`);
    this.#sql(`CREATE TABLE IF NOT EXISTS market_grants(
      id TEXT PRIMARY KEY, order_id TEXT NOT NULL REFERENCES market_deliveries(order_id),
      position INTEGER NOT NULL, data TEXT NOT NULL, UNIQUE(order_id,position))`);
    for (const table of ["market_deliveries", "market_grants"]) {
      for (const action of ["DELETE", "UPDATE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_${table}_${action}
        BEFORE ${action} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable market proof'); END`);
    }
  }

  #sql(query, ...args) { return this.#storage.sql.exec(query, ...args).toArray(); }
  #load(table, id) {
    check(graphId(id));
    const row = this.#sql("SELECT data FROM " + table + " WHERE id=?", id)[0];
    if (!row) return null;
    const { record, signature } = JSON.parse(row.data);
    const graph = pack(record, signature);
    check(graph.id === id);
    return graph;
  }
  grant(id) { return this.#load("market_grants", id); }
  delivery(id) { return this.#load("market_deliveries", id); }
  ids(order) {
    check(graphId(order));
    return Object.freeze(this.#sql("SELECT id FROM market_grants WHERE order_id=? ORDER BY position", order)
      .map(row => row.id));
  }

  #current(order, authority, currency) {
    check(this.#orders.current(order) === true && this.#authority(order.unit) === authority &&
      this.#registry.head(order.unit)?.id === currency.id &&
      this.#registry.policy(order.unit, { includeFrozen: true })?.operator === this.#operator);
  }

  #hold(order) {
    const audit = this.#escrow?.(order.unit);
    check(isEscrowAudit(audit) && audit.unit === order.unit && audit.operator === this.#operator &&
      audit.authority === this.#authority(order.unit));
    const hold = audit.order(order.id);
    check(hold && order.fulfilment !== "instant-digital" && hold.funding === order.funding &&
      hold.currency_id === this.#registry.head(order.unit)?.id && hold.terms === order.terms &&
      hold.from === order.buyer && hold.to === order.seller && hold.amount === order.amount &&
      hold.market.listing === (order.listing === null ? null : order.listing_id));
    return hold;
  }

  async #payment(id) {
    const order = this.#orders.head(id);
    check(isMarketOrder(order) && order.id === id && await this.#orders.verify(id));
    const tx_id = target(order), authority = this.#authority(order.unit);
    const currency = this.#registry.head(order.unit);
    check(currency && graphId(currency.id) && publicKey(authority));
    const proof = structuredClone(await this.#lookup(order.unit, tx_id));
    const { record, signature } = proof;
    check(record.tx_id === tx_id && record.authority === authority && record.unit === order.unit &&
      record.status === "settled" && record.currency_id === currency.id &&
      Number.isSafeInteger(record.at) && record.at >= order.at &&
      (order.fulfilment !== "instant-digital" || record.at < order.valid_until) &&
      proof.reversed_by === null && proof.digest === commitment("outputs", record) &&
      await verifies(authority, signature, "outputs", record));
    const replay = order.fulfilment !== "instant-digital" && (record.escrow || this.#escrow);
    amounts(order, record, replay ? this.#hold(order) : null);
    this.#current(order, authority, currency);
    return { order, proof, currency, authority, tx_id };
  }

  async issue(id) {
    const { order, proof, currency, authority, tx_id } = await this.#payment(id);
    const objects = order.fulfilment === "off-graph" ? [null] : order.objects;
    check(objects.length > 0 && objects.length <= 32 && new Set(objects).size === objects.length);
    const grants = await Promise.all(objects.map(async object => {
      const record = grantRecord(order, proof, currency, this.#operator, object);
      const graph = pack(record, await this.#sign("market-entitlement", record));
      await verifyMarketEntitlement(graph, record);
      return graph;
    }));
    const record = deliveryRecord(id, tx_id, this.#operator, grants.map(graph => graph.id));
    const signature = await this.#sign("market-delivery", record);
    check(await verifies(this.#operator, signature, "market-delivery", record));
    const graph = pack(record, signature);
    if (order.fulfilment === "instant-digital" && order.delivery) check(order.delivery === graph.id);
    // Signing may involve a remote custodian. Recheck the settlement
    // after it returns, before committing any of the grants.
    check((await this.#payment(id)).proof.digest === proof.digest);
    return this.#storage.transactionSync(() => {
      this.#current(order, authority, currency);
      const existing = this.#sql("SELECT id FROM market_deliveries WHERE order_id=?", id)[0];
      if (existing) {
        check(existing.id === graph.id && same(this.ids(id), record.ids));
        return graph.id;
      }
      this.#sql("INSERT INTO market_deliveries VALUES(?,?,?,?)", graph.id, id, tx_id, JSON.stringify({ record, signature }));
      for (const [index, grant] of grants.entries())
        this.#sql("INSERT INTO market_grants VALUES(?,?,?,?)", grant.id, id, index, new TextDecoder().decode(grant.bytes));
      return graph.id;
    });
  }

  async #bundle(row) {
    check(row);
    const { record, signature } = unpack(this.delivery(row.id));
    const ids = this.ids(row.order_id);
    check(ids.length > 0 && ids.length <= 32 &&
      same(record, deliveryRecord(row.order_id, row.tx_id, this.#operator, ids)) &&
      await verifies(this.#operator, signature, "market-delivery", record));
    return ids;
  }

  async authorize(id, request) {
    try {
      const { buyer, object, operation } = request;
      const graph = this.grant(id);
      const { record } = unpack(graph);
      check(publicKey(buyer) && buyer === record.buyer && record.object === object &&
        (operation === record.grant || (operation === "transfer" && record.transferable)));
      const row = this.#sql("SELECT * FROM market_deliveries WHERE order_id=?", record.order)[0];
      const ids = await this.#bundle(row);
      const { order, proof, currency, authority, tx_id } = await this.#payment(row.order_id);
      const index = ids.indexOf(id);
      check(row.tx_id === tx_id && index >= 0);
      if (order.fulfilment === "instant-digital" && order.delivery) check(order.delivery === row.id);
      const expected = order.fulfilment === "off-graph" ? null : order.objects[index];
      check(expected === object);
      await verifyMarketEntitlement(graph, grantRecord(order, proof, currency, this.#operator, object));
      check(await this.#revoked(order.unit, id) === false);
      this.#current(order, authority, currency);
      if (operation === "transfer") {
        const live = this.#registry.resolve(order.unit);
        check(live?.transferable === true && live.kind !== "provisional");
      }
      // A missing ceiling, withdrawn grant, stale owner or incomplete
      // closure must fail closed. No bytes are promoted by this check.
      return this.#eligible(Object.freeze({ ...record, operation })) === true;
    } catch { return false; }
  }

  // #32556 replay needs the exact historical set, including withdrawn
  // grants. An incomplete marketplace delivery must block the replay.
  entitlements = async ({ unit, tx_id, index, leg }) => {
    const release = leg.kind === "release" && leg.order_id !== undefined;
    if (!release && leg.kind !== "marketplace-order") return [];
    check(index === 0 && graphId(tx_id) && graphId(leg.order_id));
    const order = this.#orders.head(leg.order_id);
    check(isMarketOrder(order) && order.unit === unit && order.buyer === leg.from && order.seller === leg.to &&
      (leg.listing_id ?? null) === (order.listing === null ? null : order.listing_id) &&
      await this.#orders.verify(order.id));
    if (release) {
      const hold = this.#hold(order);
      const entry = hold.entries.find(item => item.tx_id === tx_id);
      check(hold.hold_id === leg.hold_id && entry?.kind === "release" &&
        entry.amount === leg.amount && entry.fee === (leg.fee ?? "0"));
      if (hold.settlement !== tx_id || hold.refunded !== "0") return [];
      check(hold.released === order.amount && order.settlement === tx_id);
      if (!order.delivery) return [];
    } else {
      check(order.fulfilment === "instant-digital" && order.funding === tx_id &&
        order.amount === leg.amount && (leg.fee ?? "0") === order.fee);
    }
    const row = this.#sql("SELECT * FROM market_deliveries WHERE tx_id=?", tx_id)[0];
    check(row?.order_id === leg.order_id);
    const ids = await this.#bundle(row);
    for (const id of ids) {
      await verifyMarketEntitlement(this.grant(id), { unit, tx_id, order: row.order_id,
        operator: this.#operator, authority: this.#authority(unit), buyer: leg.from, seller: leg.to });
    }
    return ids;
  };
}
