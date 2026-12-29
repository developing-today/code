// #32539. A private extension of the seller catalog. Signed listings
// contain graph addresses. No publication, copy or change of access to the
// referenced content accompanies listing, negotiation or acceptance.
import { descriptor, digest, MAX_PACK } from "../../graph/pack.mjs";
import { canReadNamespace } from "../namespace-policy.mjs";
import { graphRecord, stableId, verifyActionReceipt } from "../namespace-registry.mjs";
import { activeAccount, catalogRoot, initializeControl } from "../namespace-state.mjs";
import { acceptProvisional, isProvisionalPolicy } from "./provisional-policy.mjs";
import { verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const offers = new WeakSet();
const tiers = ["public", "internal", "private"];
const graph = value => typeof value === "string" && stableId.test(value);
const time = at => Number.isSafeInteger(at) && at >= 0 && !Object.is(at, -0);
const check = ok => requireLedger(ok, "market-unavailable");
const text = s => typeof s === "string" && s.length > 0 && s.length <= 128 && s.trim() === s &&
  !/[\p{Cc}\p{Cs}\p{Bidi_Control}\p{Zl}\p{Zp}]/u.test(s);
const match = value => value.normalize("NFKC").toLowerCase();

function field(input, name) {
  const d = Object.getOwnPropertyDescriptor(input, name);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, keys) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === keys.length);
  return Object.fromEntries(keys.map(k => [k, field(input, k)]));
}

function trade(r) {
  check(graph(r.namespace) && publicKey(r.seller) && identifier(r.unit) && identifier(r.nonce) &&
    time(r.at) && time(r.valid_until) && r.valid_until > r.at);
  amountOf(r.amount);
}

function listing(r) {
  trade(r);
  check(graph(r.era) && graph(r.terms) && text(r.title) && tiers.includes(r.classification) &&
    ["gear", "platform-goods", "compute", "privileges", "other", "currency"].includes(r.purpose));
  const input = r.objects;
  check(Array.isArray(input) && Object.getPrototypeOf(input) === Array.prototype && input.length <= 32 &&
    Reflect.ownKeys(input).length === input.length + 1);
  r.objects = Object.freeze(Array.from({ length: input.length }, (_, i) => field(input, i)));
  check(r.objects.every(graph) && new Set(r.objects).size === r.objects.length);
  if (r.purpose === "currency") check(r.fulfilment === "instant-digital" && r.objects.length === 1);
  if (r.fulfilment === "off-graph") check(!r.objects.length && identifier(r.good));
  else check(["instant-digital", "digital-on-delivery"].includes(r.fulfilment) && r.good === null && r.objects.length);
  return Object.freeze(r);
}

const listingKeys = ["namespace", "era", "seller", "title", "objects", "good", "terms", "fulfilment",
  "purpose", "classification", "unit", "amount", "nonce", "at", "valid_until"];

function offer(input) {
  const keys = ["listing", "namespace", "seller", "buyer", "actor", "unit", "amount", "nonce", "at", "valid_until"];
  if (field(input, "listing") === null) keys.push("era", "good", "terms", "purpose", "classification");
  const r = exact(input, keys);
  trade(r);
  check(publicKey(r.buyer) && r.seller !== r.buyer && [r.seller, r.buyer].includes(r.actor));
  if (r.listing === null) {
    check(keys.includes("good"));
    directTerms(r);
  } else check(graph(r.listing) && !keys.includes("good"));
  return Object.freeze(r);
}

// Without a published listing the two signatures cover the named
// off-graph good and terms directly. There is no catalog publication.
function directTerms({ listing: _, actor, buyer, ...r }) {
  return listing({ ...r, title: r.good, fulfilment: "off-graph", objects: [] });
}

function capture(kind, input) {
  const { record, signature } = exact(input, ["record", "signature"]);
  let r;
  if (kind === "listing") r = listing(exact(record, listingKeys));
  else if (kind === "offer") r = offer(record);
  else {
    check(kind === "revoke");
    r = Object.freeze(exact(record, ["target", "actor", "nonce", "at"]));
    check(graph(r.target) && publicKey(r.actor) && identifier(r.nonce) && time(r.at));
  }
  return Object.freeze({ record: r, signature });
}

const actor = signed => signed.record.actor ?? signed.record.seller;
const pack = (kind, signed) => graphRecord({ schema: "id.market-" + kind + "/v1",
  record: signed.record, signature: signed.signature });

export function marketRecord(kind, { record, signature }) {
  const signed = capture(kind, { record, signature });
  check(typeof signature === "string" && /^[0-9a-f]{128}$/.test(signature));
  return pack(kind, signed);
}

async function verified(kind, input) {
  const signed = capture(kind, input);
  check(await verifies(actor(signed), signed.signature, "market-" + kind, signed.record));
  return Object.freeze({ id: pack(kind, signed).id, ...signed });
}

export const isMarketOffer = value => offers.has(value);

export async function verifyMarketAcceptance(value, input, now = Date.now()) {
  check(isMarketOffer(value));
  const { record, signature } = exact(input, ["record", "signature"]);
  const r = exact(record, ["offer", "actor", "nonce", "at", "fees"]);
  r.fees = Object.freeze(exact(r.fees, ["bps", "flat"]));
  Object.freeze(r);
  const proposed = value.record;
  check(r.offer === value.id && r.actor === (proposed.actor === proposed.buyer ? proposed.seller : proposed.buyer) &&
    identifier(r.nonce) && time(r.at) && time(now) && proposed.at <= r.at && r.at <= now &&
    now < proposed.valid_until && time(r.fees.bps) && r.fees.bps <= 10_000);
  amountOf(r.fees.flat, true);
  check(await verifies(r.actor, signature, "market-accept", r) && value.current());
  return Object.freeze({ record: r, signature });
}

export class MarketListings {
  #storage; #authority; #catalog; #registry; #read; #ceiling; #now; #policy; #commerce; #currency;
  #cursors = new WeakMap();

  constructor(storage, { authority, catalog, registry, readable, ceiling, provisional, commerce, currency, now = Date.now }) {
    check(authority?.sql && registry && typeof readable === "function" && typeof ceiling === "function" &&
      typeof now === "function");
    this.#storage = storage;
    this.#authority = authority;
    this.#catalog = catalog;
    this.#registry = registry;
    this.#read = readable;
    this.#ceiling = ceiling;
    this.#now = now;
    this.#policy = provisional;
    this.#commerce = commerce;
    this.#currency = currency;
    initializeControl(authority.sql);
    this.#sql(`CREATE TABLE IF NOT EXISTS market_records(
      seq INTEGER PRIMARY KEY,id TEXT UNIQUE NOT NULL,kind TEXT NOT NULL,actor TEXT NOT NULL,nonce TEXT NOT NULL,
      namespace TEXT,classification TEXT,title TEXT,target TEXT UNIQUE REFERENCES market_records(id),
      data TEXT NOT NULL,proof TEXT,UNIQUE(actor,nonce))`);
    this.#sql("CREATE INDEX IF NOT EXISTS market_page ON market_records(kind,classification,seq)");
    this.#sql(`CREATE INDEX IF NOT EXISTS market_buyer_offer ON market_records(
      json_extract(data,'$.record.listing'),json_extract(data,'$.record.buyer'),actor,seq) WHERE kind='offer'`);
    this.#sql("CREATE INDEX IF NOT EXISTS market_namespace ON market_records(kind,namespace,classification,seq)");
    for (const op of ["UPDATE", "DELETE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_market_${op}
      BEFORE ${op} ON market_records BEGIN SELECT RAISE(ABORT,'immutable market event'); END`);
  }

  #sql(query, ...args) { return this.#storage.sql.exec(query, ...args).toArray(); }

  #stored(id, kind) {
    check(graph(id));
    const row = this.#sql("SELECT kind,data FROM market_records WHERE id=?", id)[0];
    check(row?.kind === kind);
    const signed = capture(kind, JSON.parse(row.data));
    check(pack(kind, signed).id === id);
    return Object.freeze({ id, ...signed });
  }

  async #load(id, kind) {
    const value = this.#stored(id, kind);
    check(await verifies(actor(value), value.signature, "market-" + kind, value.record));
    if (kind === "listing") await this.#attestation(value);
    return value;
  }

  async #attestation({ id, record }) {
    const proof = JSON.parse(this.#sql("SELECT proof FROM market_records WHERE id=?", id)[0].proof);
    const home = this.#authority.sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
    const stamp = proof.event;
    check(stamp.action === id && stamp.chain === record.era && stamp.key === record.seller &&
      stamp.classification === record.classification && stamp.member === null && stamp.timestamp >= record.at &&
      await verifyActionReceipt(proof, home));
    return proof;
  }

  #append(kind, value, proof = null) {
    const { id, record: r, signature } = value;
    const prior = this.#sql("SELECT id FROM market_records WHERE actor=? AND nonce=?", actor(value), r.nonce)[0];
    if (prior) {
      requireLedger(prior.id === id, "market-nonce-conflict");
      return;
    }
    this.#sql(`INSERT INTO market_records(id,kind,actor,nonce,namespace,classification,title,target,data,proof)
      VALUES(?,?,?,?,?,?,?,?,?,?)`, id, kind, actor(value), r.nonce, r.namespace ?? null, r.classification ?? null,
    r.title ? match(r.title) : null, r.target ?? null, JSON.stringify({ record: r, signature }), proof && JSON.stringify(proof));
  }

  #available(value) {
    const at = this.#now();
    check(time(at) && value.record.at <= at && at < value.record.valid_until &&
      !this.#sql("SELECT 1 FROM market_records WHERE target=?", value.id).length);
  }

  #visible(record, reader) {
    const ceiling = reader === null ? "public" : this.#ceiling(reader);
    check((reader === null || publicKey(reader)) && canReadNamespace(record.classification, ceiling));
    if (record.classification !== "public") check(activeAccount(this.#authority.sql, "u-" + reader));
    // The trusted resolver enforces object-specific authorization in
    // addition to classification. Neither an address nor an entitlement
    // supplies a missing dependency or a reason to promote one.
    let remaining = MAX_PACK;
    for (const id of [record.terms, ...record.objects]) {
      const row = this.#read(id, reader);
      check(row && canReadNamespace(row.classification, record.classification) &&
        canReadNamespace(row.classification, ceiling) && row.file?.kind === "file" &&
        row.bytes instanceof Uint8Array && row.bytes.length <= remaining &&
        row.bytes.length === row.file.size && descriptor(row.file) === id && digest(row.bytes) === row.file.hash);
      remaining -= row.bytes.length;
    }
  }

  #live(value, reader, agreed = null) {
    const r = value.record;
    this.#available(value);
    const sql = this.#authority.sql;
    const root = catalogRoot(sql, r.namespace);
    check(root && root.owner === "u-" + r.seller && activeAccount(sql, root.owner) && root.era === r.era &&
      root.normalized && ["none", "control"].includes(root.freeze) && canReadNamespace(root.classification, r.classification));
    this.#visible(r, r.seller);
    if (reader !== r.seller) this.#visible(r, reader);
    const unit = this.#registry.resolve(r.unit);
    check(unit && graph(unit.head));
    // An exchange sells the signed pair. The ordinary entitlement path
    // cannot sell access to the bytes of the offer as a substitute.
    if (r.purpose === "currency") {
      const active = this.#currency?.(r.objects[0]);
      check(!agreed && unit.kind !== "provisional" && active?.id === r.objects[0] &&
        active.issuer === r.seller && active.record.action === "open" &&
        active.record.take.unit === r.unit && active.record.take.amount === r.amount &&
        active.record.at <= r.at && r.valid_until <= active.record.valid_until);
    }
    if (unit.kind === "provisional") {
      const policy = this.#policy?.(r.unit);
      check(isProvisionalPolicy(policy) && unit.provisional_policy === policy.id &&
        unit.namespace === policy.namespace && unit.issuer === policy.owner && policy.provisional === r.unit &&
        this.#registry.resolve(policy.currency)?.issuer === policy.owner && unit.transferable === false);
      // A seller-authored purpose does not establish eligibility. The
      // trusted commerce service approves the actual negotiated price.
      const reviewed = agreed ? Object.freeze({ ...r, amount: agreed.amount }) : r;
      const approval = this.#commerce?.(reviewed, agreed);
      check(approval === true || graph(approval?.app));
      acceptProvisional(policy, { kind: "purchase", to: r.seller, purpose: r.purpose,
        ...(approval !== true && { app: approval.app }) });
    } else {
      check(unit.transferable === true && (unit.kind === "platform" ||
        (unit.kind === "world" && this.#registry.policy(r.unit)?.operator !== r.seller)));
    }
    return unit.head;
  }

  async publish(input) {
    const value = await verified("listing", input);
    const { record: r } = value, reader = r.classification === "public" ? null : r.seller;
    const disputed = () => catalogRoot(this.#authority.sql, r.namespace)?.freeze === "control";
    this.#live(value, reader);
    const flag = disputed();
    const proof = await this.#authority.attestAction(value.id, r.era, null, r.classification, r.seller,
      this.#now(), flag);
    return this.#storage.transactionSync(() => {
      this.#live(value, reader);
      check(disputed() === flag);
      this.#append("listing", value, proof);
      return value;
    });
  }

  // Private order evidence. Only a classification-authorized reader can
  // retrieve historical terms. This route does not re-enable a sale.
  async history(id, reader = null) {
    const value = await this.#load(id, "listing");
    check(["none", "control"].includes(catalogRoot(this.#authority.sql, value.record.namespace)?.freeze));
    this.#visible(value.record, reader);
    return value;
  }

  async provenance(id, reader = null) {
    const value = this.#stored(id, "listing");
    const proof = await this.#attestation(value);
    await this.history(id, reader);
    return graphRecord(proof);
  }

  async resolve(id, reader = null) {
    const value = await this.#load(id, "listing");
    this.#live(value, reader);
    return value;
  }

  // The exchange rechecks visibility, terms, seller and the active
  // offer through both holds and the last reversible decision.
  async currency(id, buyer) {
    check(publicKey(buyer));
    const listing = await this.#load(id, "listing");
    const { record } = listing;
    check(record.purpose === "currency" && record.seller !== buyer);
    const head = this.#live(listing, buyer);
    return Object.freeze({ listing, current: () => {
      try { return this.#live(listing, buyer) === head; } catch { return false; }
    } });
  }

  async object(id, reader = null) {
    return pack("listing", await this.resolve(id, reader));
  }

  async #proposal(value, save, selected = () => true) {
    const { record: r, id, signature } = value;
    const source = r.listing === null ? Object.freeze({ id, record: directTerms(r), signature }) :
      await this.#load(r.listing, "listing");
    const l = source.record;
    check(l.namespace === r.namespace && l.seller === r.seller && l.unit === r.unit &&
      l.at <= r.at && r.valid_until <= l.valid_until);
    const inspect = () => {
      check(selected());
      this.#available(value);
      return this.#live(source, r.buyer, r);
    };
    const head = this.#storage.transactionSync(() => {
      const snapshot = inspect();
      if (save) this.#append("offer", value);
      return snapshot;
    });
    const result = { ...value, listing: r.listing ? source : null };
    Object.defineProperty(result, "current", { value() {
      try { return inspect() === head; } catch { return false; }
    } });
    offers.add(result);
    return Object.freeze(result);
  }

  async offer(input) {
    return this.#proposal(await verified("offer", input), true);
  }

  // Only the seller's latest proposal to this buyer can appear as a
  // catalog checkout. An expired or withdrawn proposal never silently
  // falls back to a different price.
  async forBuyer(id, buyer) {
    check(graph(id) && publicKey(buyer));
    const listing = await this.resolve(id, buyer);
    const latest = () => this.#sql(`SELECT id FROM market_records WHERE kind='offer' AND
      json_extract(data,'$.record.listing')=? AND json_extract(data,'$.record.buyer')=?
      AND actor=? ORDER BY seq DESC LIMIT 1`, id, buyer, listing.record.seller)[0]?.id;
    const selected = latest();
    check(selected);
    // Repeat selection in the opening transaction. The seller can post
    // a replacement while the acceptance signature is being verified.
    const offer = await this.#proposal(await this.#load(selected, "offer"), false, () => latest() === selected);
    check(offer.record.buyer === buyer && offer.record.actor === listing.record.seller && offer.listing?.id === id);
    return offer;
  }

  async resolveOffer(id) {
    return this.#proposal(await this.#load(id, "offer"), false);
  }

  // MarketOrders passes a trusted immutable order already admitted with
  // both signatures. Re-read the matching graph IDs on the commit lane,
  // including after restart. This callback does not admit a new order.
  active(order) {
    try {
      const value = this.#stored(order.offer_id, "offer");
      const r = value.record;
      const source = r.listing === null ? { id: value.id, record: directTerms(r) } :
        this.#stored(r.listing, "listing");
      check(order.listing_id === source.id && order.seller === r.seller && order.buyer === r.buyer &&
        order.unit === r.unit && order.amount === r.amount && order.namespace === r.namespace);
      this.#available(value);
      this.#live(source, r.buyer, r);
      return true;
    } catch { return false; }
  }

  async revoke(input) {
    const value = await verified("revoke", input), r = value.record;
    const target = this.#sql("SELECT actor,kind,data FROM market_records WHERE id=?", r.target)[0];
    check(target && target.actor === r.actor && ["listing", "offer"].includes(target.kind));
    const original = await this.#load(r.target, target.kind);
    check(actor(original) === r.actor && r.at >= original.record.at);
    this.#storage.transactionSync(() => {
      const now = this.#now();
      check(time(now) && r.at <= now);
      this.#append("revoke", value);
    });
    return value;
  }

  // Catalog reads stay separate from its shared public app snapshot.
  // Bound work even for an empty result. The opaque continuation carries
  // no private IDs or aggregate counts and belongs to this reader/query.
  async page(reader = null, { namespace = null, query = "", after = null, limit = 20 } = {}) {
    check((reader === null || publicKey(reader)) && (namespace === null || graph(namespace)) &&
      (query === "" || text(query)) && Number.isSafeInteger(limit) && limit > 0 && limit <= 50);
    const level = reader === null ? "public" : this.#ceiling(reader);
    const classes = tiers.filter(c => canReadNamespace(c, level));
    check(classes.length);
    const q = match(query);
    let seq = 0;
    if (after !== null) {
      const cursor = this.#cursors.get(after);
      check(cursor && cursor.reader === reader && cursor.namespace === namespace && cursor.q === q);
      seq = cursor.seq;
    }
    const sql = `SELECT seq,id,title FROM market_records WHERE kind='listing' AND seq>?
      AND classification IN (${classes.map(() => "?").join(",")})` +
      (namespace ? " AND namespace=?" : "") + " ORDER BY seq LIMIT ?";
    const args = [seq, ...classes, ...(namespace ? [namespace] : []), limit + 1];
    const rows = this.#catalog ? this.#catalog.rows(sql, ...args) : this.#sql(sql, ...args);
    const results = [];
    for (const row of rows.slice(0, limit)) {
      if (!row.title.includes(q)) continue;
      try { results.push(await this.resolve(row.id, reader)); }
      catch { /* Unavailable records stay out of discovery. */ }
    }
    // An earlier row may have been withdrawn while the next signature
    // was being verified. Repeat each live check in this final turn.
    const listings = results.filter(value => {
      try { this.#live(value, reader); return true; } catch { return false; }
    });
    const next = rows.length > limit ? Object.freeze({}) : null;
    if (next) this.#cursors.set(next, { reader, namespace, q, seq: rows[limit - 1].seq });
    return Object.freeze({ listings: Object.freeze(listings), next });
  }
}
