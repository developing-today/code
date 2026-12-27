// #32541. These are private referrals between authenticated review lanes.
// The classifier reads the currency registry, immutable market order and
// verified object ownership. A claimant cannot choose a review lane.
import { canReadNamespace } from "../namespace-policy.mjs";
import { graphRecord, stableId } from "../namespace-registry.mjs";
import { isMarketOrder } from "./market-orders.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const graph = id => typeof id === "string" && stableId.test(id);
const time = at => Number.isSafeInteger(at) && at >= 0 && !Object.is(at, -0);
const check = ok => requireLedger(ok, "payment-route-unavailable");
const single = worlds => worlds.size === 1 ? worlds.values().next().value : null;
const pack = (kind, value) => graphRecord({ schema: "id.payment-case-" + kind + "/v1",
  record: value.record, signature: value.signature });

function field(input, key) {
  const d = Object.getOwnPropertyDescriptor(input, key);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, fields) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === fields.length);
  return Object.freeze(Object.fromEntries(fields.map(key => [key, field(input, key)])));
}

async function capture(kind, input) {
  const { record, signature } = exact(input, ["record", "signature"]);
  const fields = kind === "forward" ? ["kind", "subject", "world", "actor", "proof", "nonce", "at"] :
    ["kind", "payment", "related", "actor", "nonce", "at"];
  if (kind === "forward" && field(record, "kind") !== "case") fields.push("unit");
  const r = exact(record, fields);
  check(publicKey(r.actor) && identifier(r.nonce) && time(r.at));
  if (kind === "link") check(graph(r.payment) && graph(r.related) && ["dispute", "takedown"].includes(r.kind));
  else check(graph(r.subject) && graph(r.world) && graph(r.proof) &&
    (r.kind === "case" ? !Object.hasOwn(r, "unit") : ["queue", "contest"].includes(r.kind) && identifier(r.unit)));
  check(await verifies(r.actor, signature, "case-" + kind, r));
  return Object.freeze({ id: pack(kind, { record: r, signature }).id, record: r, signature });
}

function restore(kind, row) {
  check(row);
  const { record, signature } = JSON.parse(row.data);
  check(pack(kind, { record, signature }).id === row.id && record.actor === row.actor && record.nonce === row.nonce);
  return Object.freeze({ id: row.id, record: Object.freeze(record), signature });
}

function cause(ledger, tx_id, hash, kind) {
  const stored = ledger.read("SELECT event FROM ledger_log WHERE hash=?", hash);
  check(stored);
  const { record, signature } = JSON.parse(stored.event);
  const expected = kind === "queue" ? "escalate" : "contest";
  check(record.unit === ledger.unit && record.authority === ledger.policy.authority && record.tx_id === tx_id &&
    record.state === expected && commitment("entry", { record, signature }) === hash);
  const action = record.detail.record;
  check(action.unit === ledger.unit && action.tx_id === tx_id && publicKey(action.account));
  return { record, signature };
}

export class CaseRouting {
  #storage; #registry; #orders; #operator; #admin; #object; #filing; #ledger; #control; #takedown; #ceiling; #now;

  constructor(storage, { registry, orders, operator, worldOf, administrator, filing, ledger,
    namespaceControl, takedown, ceiling, now = Date.now }) {
    check(publicKey(operator) && registry && typeof now === "function");
    this.#storage = storage;
    this.#registry = registry;
    this.#orders = orders;
    this.#operator = operator;
    this.#admin = administrator;
    this.#object = worldOf;
    this.#filing = filing;
    this.#ledger = ledger;
    this.#control = namespaceControl;
    this.#takedown = takedown;
    this.#ceiling = ceiling;
    this.#now = now;
    this.#sql(`CREATE TABLE IF NOT EXISTS payment_forwards(
      id TEXT PRIMARY KEY, kind TEXT NOT NULL, proof TEXT NOT NULL, actor TEXT NOT NULL, nonce TEXT NOT NULL,
      data TEXT NOT NULL, UNIQUE(actor,nonce), UNIQUE(kind,proof,actor))`);
    this.#sql(`CREATE TABLE IF NOT EXISTS payment_case_links(
      id TEXT PRIMARY KEY, payment TEXT NOT NULL, related TEXT NOT NULL, actor TEXT NOT NULL, nonce TEXT NOT NULL,
      data TEXT NOT NULL, UNIQUE(actor,nonce), UNIQUE(payment,related))`);
    this.#sql("CREATE INDEX IF NOT EXISTS payment_case_reverse ON payment_case_links(related,payment)");
    for (const table of ["payment_forwards", "payment_case_links"]) for (const op of ["UPDATE", "DELETE"])
      this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_${table}_${op} BEFORE ${op} ON ${table}
        BEGIN SELECT RAISE(ABORT,'immutable payment referral'); END`);
  }

  #sql(query, ...args) { return this.#storage.sql.exec(query, ...args).toArray(); }

  #unit(name) {
    const row = this.#registry.head(name);
    const policy = this.#registry.policy(name, { includeFrozen: true });
    check(row && policy && row.id === policy.currency_id && row.issuer === policy.issuer &&
      this.#operator === policy.operator);
    const worlds = new Set();
    if (row.kind === "world") {
      check(graph(row.world) && row.issuer !== this.#operator);
      worlds.add(row.world);
    } else check(["platform", "provisional"].includes(row.kind) && row.world === null);
    return worlds;
  }

  #collect(order, worlds) {
    check(isMarketOrder(order) && this.#orders.current(order));
    for (const id of order.objects) {
      const world = this.#object?.(id, order);
      // Only an explicit null from the trusted graph resolver denotes
      // objects outside a world. Unavailable metadata blocks routing.
      check(world === null || graph(world));
      if (world) worlds.add(world);
    }
  }

  world(order) {
    const worlds = this.#unit(order.unit);
    this.#collect(order, worlds);
    return single(worlds);
  }

  #matter(id) {
    const filing = this.#filing?.(id);
    check(graph(id) && filing?.id === id && graph(filing.order));
    const order = this.#orders.head(filing.order);
    check(order && filing.buyer === order.buyer && filing.seller === order.seller);
    return order;
  }

  #authorized(world, key) {
    return publicKey(key) && key !== this.#operator && this.#admin?.(world, key) === true;
  }

  #forwarded(kind, subject, proof, world, unit) {
    const rows = this.#sql("SELECT * FROM payment_forwards WHERE kind=? AND proof=?", kind, proof);
    for (const row of rows) {
      const value = restore("forward", row), r = value.record;
      if (r.kind === kind && r.subject === subject && r.proof === proof && r.world === world &&
          r.unit === unit && this.#authorized(world, r.actor)) return value;
    }
    requireLedger(false, "world-admin-required");
  }

  requireCase(order, filingId) {
    const world = this.world(order);
    check(this.#matter(filingId).id === order.id);
    if (world) this.#forwarded("case", order.id, filingId, world);
    return true;
  }

  transactionWorld(ledger, id) {
    check(graph(id) && ledger.env.CURRENCY_REGISTRY === this.#registry && ledger.policy.operator === this.#operator);
    const worlds = this.#unit(ledger.unit);
    const tx = ledger.transaction(id);
    check(tx?.status === "settled" && tx.unit === ledger.unit && tx.tx_id === id &&
      tx.currency_id === this.#registry.head(ledger.unit).id);
    if (tx.market) {
      const order = this.#orders.head(tx.market.order);
      check(order?.unit === ledger.unit && tx.market.seller === order.seller && tx.market.buyer === order.buyer);
      this.#collect(order, worlds);
    }
    for (const { object } of tx.bundle?.objects ?? []) {
      const world = this.#object?.(object, tx.bundle);
      check(world === null || graph(world));
      if (world) worlds.add(world);
    }
    for (const item of tx.app_bindings ?? []) {
      const binding = ledger.env.APP_BINDINGS?.asOfTime(item.app, tx.at, item.binding_id);
      check(binding?.key === item.key && binding.version === item.version && graph(binding.world));
      worlds.add(binding.world);
    }
    return single(worlds);
  }

  reviewers(world, owners) {
    return owners.filter(actor => this.#authorized(world, actor));
  }

  async forward(input) {
    const value = await capture("forward", input), r = value.record;
    let confirm;
    if (r.kind === "case") {
      const order = this.#matter(r.proof);
      check(order.id === r.subject && r.at >= order.at && await this.#orders.verify(order.id));
      confirm = () => this.#matter(r.proof).id === order.id && this.world(order) === r.world;
    } else {
      const ledger = this.#ledger(r.unit);
      check(ledger?.unit === r.unit && ledger.env.CASE_ROUTING === this);
      const { record, signature } = cause(ledger, r.subject, r.proof, r.kind);
      const detail = record.detail;
      check(r.at >= record.at && await verifies(ledger.policy.authority, signature, "event", record) &&
        await verifies(detail.record.account, detail.signature, record.state, detail.record));
      if (r.kind === "queue") check(detail.record.target === "world" && detail.site === null &&
        detail.world_id === r.world && detail.world.includes(r.actor));
      confirm = () => this.#ledger(r.unit) === ledger && ledger.env.CASE_ROUTING === this &&
        this.transactionWorld(ledger, r.subject) === r.world &&
        ledger.policy.world_owners?.includes(r.actor) && !ledger.policy.disabled_keys?.includes(r.actor);
    }
    return this.#storage.transactionSync(() => {
      const now = this.#now();
      check(time(now) && r.at <= now && this.#authorized(r.world, r.actor) && confirm());
      const prior = this.#sql("SELECT id FROM payment_forwards WHERE actor=? AND nonce=?", r.actor, r.nonce)[0];
      if (prior) check(prior.id === value.id);
      else this.#sql("INSERT INTO payment_forwards VALUES(?,?,?,?,?,?)",
        value.id, r.kind, r.proof, r.actor, r.nonce, JSON.stringify(value));
      return value;
    });
  }

  queueReferral(ledger, tx, account, world, events) {
    const event = events.find(e => e.record.detail.record.target === "world");
    requireLedger(event, "world-admin-required");
    const { record } = cause(ledger, tx, event.hash, "queue");
    const detail = record.detail;
    check(detail.record.account === account && detail.world_id === world);
    const approved = this.#forwarded("queue", tx, event.hash, world, ledger.unit);
    const admin = approved.record.actor;
    check(detail.world.includes(admin) && ledger.policy.world_owners?.includes(admin) &&
      !ledger.policy.disabled_keys?.includes(admin));
    return approved.id;
  }

  contestReferral(ledger, tx, proof, world) {
    const approved = this.#forwarded("contest", tx, proof, world, ledger.unit);
    check(ledger.policy.world_owners?.includes(approved.record.actor) &&
      !ledger.policy.disabled_keys?.includes(approved.record.actor));
    return approved.id;
  }

  // Each side retains its own records and remedies. The edge carries
  // identifiers only and is visible to an authorized internal reviewer.
  #linked(r, reader) {
    const order = this.#matter(r.payment);
    check(reader === this.#operator && r.actor === reader && this.requireCase(order, r.payment));
    const ceiling = this.#ceiling(reader);
    check(canReadNamespace("internal", ceiling) && canReadNamespace(order.classification, ceiling));
    if (r.kind === "dispute") {
      const cases = this.#control.disputes(order.namespace, "u-" + reader);
      check(cases.some(row => row.caseId === r.related && row.events?.some(e => e.id === r.related &&
        e.operation === "file")));
    } else {
      const request = this.#takedown?.(r.related, reader);
      check(r.kind === "takedown" && request?.id === r.related && request.namespace === order.namespace &&
        canReadNamespace(request.classification, ceiling));
    }
  }

  async link(input) {
    const value = await capture("link", input), r = value.record;
    return this.#storage.transactionSync(() => {
      const now = this.#now();
      check(time(now) && r.at <= now);
      this.#linked(r, r.actor);
      const prior = this.#sql("SELECT id FROM payment_case_links WHERE actor=? AND nonce=?", r.actor, r.nonce)[0];
      if (prior) check(prior.id === value.id);
      else this.#sql("INSERT INTO payment_case_links VALUES(?,?,?,?,?,?)",
        value.id, r.payment, r.related, r.actor, r.nonce, JSON.stringify(value));
      return value;
    });
  }

  #links(column, id, reader) {
    check(graph(id) && reader === this.#operator);
    const result = this.#sql("SELECT * FROM payment_case_links WHERE " + column + "=? ORDER BY id", id).map(row => {
      const link = restore("link", row);
      check(link.record[column] === id);
      this.#linked(link.record, reader);
      return link;
    });
    return Object.freeze(result);
  }

  forPayment(id, reader) { return this.#links("payment", id, reader); }
  forNamespace(id, reader) { return this.#links("related", id, reader); }
}

// Old, unregistered single-ledger fixtures and plain platform movements
// have no world matter. A registered world or market item needs a live
// classifier even if the caller asks only for site review.
export function transactionRoute(ledger, tx) {
  const registry = ledger.env.CURRENCY_REGISTRY;
  if (!registry) {
    const stored = ledger.transaction(tx);
    check(!ledger.policy.currency_id && !stored?.currency_id && !stored?.market && !stored?.bundle && !stored?.app_bindings?.length);
    return null;
  }
  const row = registry.head(ledger.unit);
  const result = ledger.transaction(tx);
  check(row && row.id === ledger.policy.currency_id && result?.status === "settled");
  if (row.kind !== "world" && !result.market && !result.bundle?.objects?.length && !result.app_bindings?.length) return null;
  const routes = ledger.env.CASE_ROUTING;
  check(routes instanceof CaseRouting);
  const world = routes.transactionWorld(ledger, tx);
  return world ? { routes, world } : null;
}
