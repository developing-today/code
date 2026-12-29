// #32540. Private delivery of an exact graph object set under the
// existing access rules. A signed off-graph reference is evidence only.
// Lasting purchase entitlements remain the settlement service's job.
import { descriptor, digest, MAX_PACK } from "../../graph/pack.mjs";
import { canReadNamespace } from "../namespace-policy.mjs";
import { graphRecord, stableId } from "../namespace-registry.mjs";
import { isEscrowEvidence } from "./escrow-evidence.mjs";
import { isEscrowTerms } from "./escrow-terms.mjs";
import { isMarketOrder } from "./market-orders.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const graph = id => typeof id === "string" && stableId.test(id);
const epoch = at => Number.isSafeInteger(at) && at >= 0 && !Object.is(at, -0);
const check = ok => requireLedger(ok, "delivery-unavailable");
const sig = value => typeof value === "string" && /^[a-f0-9]{128}$/.test(value);
const transfer = signed => graphRecord({
  schema: signed.record.external === null ? "id.escrow-transfer/v1" : "id.escrow-external-proof/v1",
  record: signed.record, signature: signed.signature,
});
const receipt = value => graphRecord({ schema: "id.escrow-delivery/v1", ...value });

function field(input, key) {
  const d = Object.getOwnPropertyDescriptor(input, key);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, keys) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === keys.length);
  return Object.fromEntries(keys.map(key => [key, field(input, key)]));
}

function capture(input) {
  const { record, signature } = exact(input, ["record", "signature"]);
  const r = exact(record, ["order", "agreement", "terms", "funding", "buyer", "seller", "milestone",
    "objects", "external", "nonce", "at"]);
  check(sig(signature) && [r.order, r.agreement, r.terms, r.funding].every(graph) &&
    publicKey(r.buyer) && publicKey(r.seller) && identifier(r.milestone) && identifier(r.nonce) && epoch(r.at));
  const refs = r.objects;
  check(Array.isArray(refs) && Object.getPrototypeOf(refs) === Array.prototype && refs.length <= 32 &&
    Reflect.ownKeys(refs).length === refs.length + 1);
  r.objects = Object.freeze(Array.from({ length: refs.length }, (_, i) => field(refs, i)));
  check(r.objects.every(graph) && (r.objects.length ? r.external === null : graph(r.external)));
  return Object.freeze({ record: Object.freeze(r), signature });
}

function matches(order, r) {
  check(isMarketOrder(order) && order.id === r.order && order.funding === r.funding &&
    order.terms === r.terms && r.agreement === commitment("escrow-agreement", { order: r.order, terms: r.terms }) &&
    order.buyer === r.buyer && order.seller === r.seller && order.at <= r.at &&
    order.fulfilment === (r.external === null ? "digital-on-delivery" : "off-graph") &&
    r.objects.length === order.objects.length && r.objects.every((id, i) => order.objects[i] === id));
}

function agreement(terms, r, at) {
  check(isEscrowTerms(terms) && terms.order === r.order && terms.id === r.agreement &&
    terms.terms === r.terms && terms.seller === r.seller && terms.buyer === r.buyer &&
    terms.milestones.some(m => m.name === r.milestone) &&
    epoch(at) && r.at <= at && at < terms.deliver_by && at < terms.expires);
}

function stamp(signed, authority, at) {
  const source = transfer(signed).id;
  return Object.freeze({ transfer: signed.record.external === null ? source : null,
    external: signed.record.external === null ? null : source, authority, at,
    kind: signed.record.external === null ? "graph-transfer" : "off-graph-proof" });
}

export class EscrowDelivery {
  #storage; #orders; #authority; #sign; #read; #ceiling; #external; #evidence; #now;
  #verified = new Map();

  constructor(storage, { orders, authority, sign, readable, ceiling, external, evidence, now = Date.now }) {
    check(publicKey(authority) && [sign, readable, ceiling, now].every(f => typeof f === "function"));
    this.#storage = storage;
    this.#orders = orders;
    this.#authority = authority;
    this.#sign = sign;
    this.#read = readable;
    this.#ceiling = ceiling;
    this.#external = external;
    this.#evidence = evidence;
    this.#now = now;
    this.#sql(`CREATE TABLE IF NOT EXISTS escrow_deliveries(
      id TEXT PRIMARY KEY, order_id TEXT NOT NULL, milestone TEXT NOT NULL, nonce TEXT NOT NULL,
      body TEXT NOT NULL, UNIQUE(order_id,milestone), UNIQUE(order_id,nonce))`);
    for (const action of ["UPDATE", "DELETE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_delivery_${action}
      BEFORE ${action} ON escrow_deliveries BEGIN SELECT RAISE(ABORT,'immutable delivery'); END`);
  }

  #sql(q, ...args) { return this.#storage.sql.exec(q, ...args).toArray(); }

  #source(order, r, reader) {
    const ceiling = this.#ceiling(reader);
    check(canReadNamespace(order.classification, ceiling));
    if (r.external !== null) {
      check(this.#external?.(r.external, order, r.milestone) === true);
      return [];
    }
    let remaining = MAX_PACK;
    return r.objects.map(id => {
      const row = this.#read(id, reader);
      check(row?.file?.kind === "file" && canReadNamespace(row.classification, order.classification) &&
        canReadNamespace(row.classification, ceiling) && row.bytes instanceof Uint8Array && row.bytes.length <= remaining);
      const file = structuredClone(row.file), bytes = Uint8Array.from(row.bytes);
      check(descriptor(file) === id && file.size === bytes.length && file.hash === digest(bytes));
      remaining -= bytes.length;
      return { id, file, bytes };
    });
  }

  #load(id) {
    check(graph(id));
    const row = this.#sql("SELECT * FROM escrow_deliveries WHERE id=?", id)[0];
    check(row);
    const data = JSON.parse(row.body);
    const signed = capture({ record: data.record, signature: data.signature });
    const r = signed.record, proof = stamp(signed, this.#authority, data.at);
    check(row.order_id === r.order && row.milestone === r.milestone && row.nonce === r.nonce &&
      epoch(data.at) && r.at <= data.at && sig(data.attestation));
    const value = Object.freeze({ ...signed, ...proof, attestation: data.attestation });
    check(receipt(value).id === id && JSON.stringify(value) === row.body);
    return { value, proof };
  }

  #live(order, terms, record) {
    matches(order, record);
    const at = this.#now();
    agreement(terms, record, at);
    check(this.#orders.current(order) && order.state === "funded" && order.updated <= at);
    this.#source(order, record, record.seller);
    this.#source(order, record, record.buyer);
    return at;
  }

  async record(terms, input) {
    const signed = capture(input), r = signed.record;
    const order = this.#orders.head(r.order);
    check(await verifies(r.seller, signed.signature, "escrow-transfer", r) && await this.#orders.verify(r.order));
    const proof = stamp(signed, this.#authority, this.#live(order, terms, r));
    const attestation = await this.#sign("escrow-delivery", proof);
    check(await verifies(this.#authority, attestation, "escrow-delivery", proof));
    const value = { ...signed, ...proof, attestation };
    const id = this.#storage.transactionSync(() => {
      check(this.#live(order, terms, r) >= proof.at);
      const prior = this.#sql("SELECT id FROM escrow_deliveries WHERE order_id=? AND milestone=?",
        r.order, r.milestone)[0];
      if (prior) {
        const saved = this.#load(prior.id);
        check(saved.proof.transfer === proof.transfer && saved.proof.external === proof.external);
        return prior.id;
      }
      const id = receipt(value).id;
      this.#sql("INSERT INTO escrow_deliveries VALUES(?,?,?,?,?)", id, r.order, r.milestone, r.nonce, JSON.stringify(value));
      return id;
    });
    // Reauthenticate a stored retry as well as the original. The journal's
    // synchronous check can only use an authenticated in-process projection.
    await this.receipt(id, r.seller);
    return id;
  }

  async receipt(id, reader) {
    const { value, proof } = this.#load(id);
    const { record: r, signature, attestation } = value;
    check(reader === r.seller || reader === r.buyer);
    const order = this.#orders.head(r.order);
    matches(order, r);
    check(await verifies(r.seller, signature, "escrow-transfer", r) &&
      await verifies(this.#authority, attestation, "escrow-delivery", proof) &&
      await this.#orders.verify(r.order) && this.#orders.current(order) &&
      canReadNamespace(order.classification, this.#ceiling(reader)));
    this.#verified.set(id, order.head);
    return receipt(value);
  }

  async source(id, reader) {
    await this.receipt(id, reader);
    return transfer(this.#load(id).value);
  }

  verify = (terms, event) => {
    try {
      if (event.action !== "deliver") return false;
      const { value } = this.#load(event.proof);
      const r = value.record, order = this.#orders.head(r.order);
      check(this.#verified.get(event.proof) === order.head && event.order === r.order &&
        event.agreement === r.agreement && event.actor === r.seller && event.milestone === r.milestone);
      agreement(terms, r, value.at);
      return this.#live(order, terms, r) >= value.at;
    } catch { return false; }
  };

  async read(id, buyer) {
    const graph = await this.receipt(id, buyer);
    const { value } = this.#load(id), r = value.record;
    check(r.buyer === buyer && r.external === null);
    const evidence = this.#evidence();
    const snapshot = evidence.snapshot(r.order);
    check(await evidence.verify(r.order) && isEscrowEvidence(snapshot) && !snapshot.disputed && !snapshot.decision &&
      !snapshot.refund.some(row => row.milestone === r.milestone) &&
      snapshot.delivery.some(row => row.milestone === r.milestone && row.proof === id));
    const order = this.#orders.head(r.order);
    matches(order, r);
    // Once payment completes the ordinary entitlement path takes over.
    check(evidence.deliverable(r.order, r.milestone));
    check(["funded", "delivered"].includes(order.state) && order.head === this.#verified.get(id));
    return { receipt: graph, objects: this.#source(order, r, buyer) };
  }
}
