// #32557. Rates are signed by a world treasury. A quote never reserves
// money. The two ledger participants must still hold the exact amounts.
import { descriptor, digest } from "../../graph/pack.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const schema = "id.currency-desk/v1";
const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const clock = ms => Number.isSafeInteger(ms) && ms >= 0 && !Object.is(ms, -0);
const check = ok => requireLedger(ok, "bad-exchange-terms");
const admitted = new WeakSet(), prechecked = new WeakSet();

export function isExchangeOrder(order, { funded = false } = {}) {
  return (funded ? prechecked : admitted).has(order);
}

function field(input, key) {
  const d = Object.getOwnPropertyDescriptor(input, key);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, keys) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === keys.length);
  return Object.fromEntries(keys.map(key => [key, field(input, key)]));
}

function pair(r) {
  r.give = Object.freeze(exact(r.give, ["unit", "amount", "funding"]));
  r.take = Object.freeze(exact(r.take, ["unit", "amount"]));
  check(identifier(r.give.unit) && identifier(r.take.unit) && r.give.unit !== r.take.unit &&
    ["issuance", "balance"].includes(r.give.funding) && clock(r.valid_until));
  amountOf(r.give.amount);
  amountOf(r.take.amount);
  return Object.freeze(r);
}

function offer(input) {
  const open = field(input, "action") === "open";
  const r = exact(input, open ? ["action", "desk", "give", "take", "previous", "at", "valid_until"] :
    ["action", "desk", "previous", "at"]);
  check(identifier(r.desk) && clock(r.at) && (graph(r.previous) || (open && r.previous === null)));
  if (open) {
    check(r.action === "open" && clock(r.valid_until) && r.at < r.valid_until);
    return pair(r);
  }
  check(r.action === "close");
  return Object.freeze(r);
}

function exchange(input) {
  const keys = ["desk", "issuer", "buyer", "give", "take", "offer", "idempotency_key", "valid_until"];
  const listed = input && Object.hasOwn(input, "listing");
  const r = exact(input, listed ? [...keys, "listing"] : keys);
  if (listed) check(graph(r.listing) && graph(r.offer));
  check(identifier(r.desk) && publicKey(r.issuer) && publicKey(r.buyer) && r.issuer !== r.buyer &&
    (r.offer === null || graph(r.offer)) && identifier(r.idempotency_key));
  return pair(r);
}

function pack(body) {
  const bytes = new TextEncoder().encode(JSON.stringify(body));
  const file = { kind: "file", format: "record", label: schema, hash: digest(bytes), size: bytes.length, sources: [] };
  return { id: descriptor(file), file, bytes };
}

function event(row) {
  if (!row) return null;
  const body = JSON.parse(row.data);
  const r = offer(body.record);
  check(body.schema === schema && pack(body).id === row.id && r.desk === row.desk &&
    r.previous === row.previous && (r.action === "close" ||
      (r.give.unit === row.give_unit && r.take.unit === row.take_unit)));
  return Object.freeze({ ...body, record: r, id: row.id, seq: row.seq });
}

function price(rate, amount) {
  const total = amountOf(amount) * amountOf(rate.take.amount);
  const divisor = amountOf(rate.give.amount);
  requireLedger(total % divisor === 0n, "fractional-exchange-amount");
  const payment = String(total / divisor);
  amountOf(payment);
  return payment;
}

async function funds(ledger, id, amount) {
  const row = await ledger.account(id);
  check(row?.id === id && !row.frozen_by);
  if (id === "issuance") {
    const issued = row.available === "0" ? 0n : amountOf(row.available.slice(1));
    check(row.available === String(-issued));
    amountOf(String(issued + amountOf(amount)));
  } else {
    requireLedger(amountOf(row.available, true) >= amountOf(amount), "insufficient-funds");
  }
}

export class CurrencyDesk {
  #storage; #registry; #ledger; #now; #listings;
  constructor(storage, { registry, ledger, listings, now = Date.now }) {
    check(registry && typeof ledger === "function" && typeof now === "function");
    this.#storage = storage;
    this.#registry = registry;
    this.#ledger = ledger;
    this.#listings = listings;
    this.#now = now;
    this.#sql(`CREATE TABLE IF NOT EXISTS currency_desk_events (
      seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, desk TEXT NOT NULL, give_unit TEXT NOT NULL,
      take_unit TEXT NOT NULL, previous TEXT UNIQUE REFERENCES currency_desk_events(id), data TEXT NOT NULL)`);
    this.#sql(`CREATE UNIQUE INDEX IF NOT EXISTS currency_desk_first
      ON currency_desk_events(desk,give_unit,take_unit) WHERE previous IS NULL`);
    this.#sql("CREATE INDEX IF NOT EXISTS currency_desk_pairs ON currency_desk_events(desk,give_unit,take_unit,seq)");
    this.#sql("CREATE INDEX IF NOT EXISTS currency_desk_history ON currency_desk_events(desk,seq)");
    for (const op of ["UPDATE", "DELETE"])
      this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_currency_desk_${op} BEFORE ${op} ON currency_desk_events
        BEGIN SELECT RAISE(ABORT,'immutable currency desk'); END`);
  }

  #sql(q, ...params) { return this.#storage.sql.exec(q, ...params).toArray(); }
  #read(id) {
    check(graph(id));
    return this.#sql("SELECT * FROM currency_desk_events WHERE id=?", id)[0];
  }

  history(desk, after = 0, limit = 100) {
    check(identifier(desk) && clock(after) && Number.isSafeInteger(limit) && limit > 0 && limit <= 100);
    return Object.freeze(this.#sql("SELECT * FROM currency_desk_events WHERE desk=? AND seq>? ORDER BY seq LIMIT ?",
      desk, after, limit).map(event));
  }

  provenance(id) {
    const row = this.#read(id);
    return event(row) && pack(JSON.parse(row.data));
  }

  head(desk, give, take) {
    check(identifier(desk) && identifier(give) && identifier(take));
    return event(this.#sql(`SELECT * FROM currency_desk_events WHERE desk=? AND give_unit=? AND take_unit=?
      ORDER BY seq DESC LIMIT 1`, desk, give, take)[0]);
  }

  #world(desk) {
    const market = this.#registry.resolve(desk);
    const operator = this.#registry.policy(desk)?.operator;
    requireLedger(market?.kind === "world" && publicKey(operator) && market.issuer !== operator, "desk-unavailable");
    return { market, operator };
  }

  #pair(r, market) {
    const give = this.#registry.resolve(r.give.unit), take = this.#registry.resolve(r.take.unit);
    requireLedger(give?.transferable && take?.transferable &&
      give.kind !== "provisional" && take.kind !== "provisional" &&
      this.#registry.accepts(r.desk, r.take.unit), "currency-unavailable");
    check(r.give.funding === "balance" || (give.unit === market.unit && give.issuer === market.issuer));
    return [market.head, give.head, take.head];
  }

  async commit(input) {
    const { record, signature } = exact(input, ["record", "signature"]);
    const r = offer(record);
    const { issuer } = this.#world(r.desk).market;
    check(await verifies(issuer, signature, "currency-desk", r));
    const body = { schema, issuer, record: r, signature };
    const { id } = pack(body);
    return this.#storage.transactionSync(() => {
      const { market } = this.#world(r.desk);
      const now = this.#now();
      check(issuer === market.issuer && clock(now) && market.at <= r.at && r.at <= now);
      const previous = r.previous && this.#read(r.previous);
      if (r.previous) check(event(previous)?.record.desk === r.desk);
      const give = r.give?.unit ?? previous.give_unit, take = r.take?.unit ?? previous.take_unit;
      const prior = this.head(r.desk, give, take);
      if (prior?.id === id) return prior;
      requireLedger((prior?.id ?? null) === r.previous && (!prior || prior.record.at <= r.at), "stale-desk-offer");
      if (r.action === "open") {
        check(now < r.valid_until);
        this.#pair(r, market);
      } else {
        check(prior?.record.action === "open");
      }
      this.#sql(`INSERT INTO currency_desk_events(id,desk,give_unit,take_unit,previous,data)
        VALUES(?,?,?,?,?,?)`, id, r.desk, give, take, r.previous, JSON.stringify(body));
      return this.head(r.desk, give, take);
    });
  }

  resolve(id) {
    const result = event(this.#read(id));
    if (result?.record.action !== "open") return null;
    const r = result.record, now = this.#now();
    if (!clock(now) || now < r.at || now >= r.valid_until || this.head(r.desk, r.give.unit, r.take.unit).id !== id)
      return null;
    const market = this.#registry.resolve(r.desk);
    if (market?.issuer !== result.issuer || !this.#registry.resolve(r.give.unit) ||
        !this.#registry.accepts(r.desk, r.take.unit)) return null;
    this.#pair(r, market);
    return result;
  }

  object(id) {
    const active = this.resolve(id);
    check(active);
    const { issuer, record, signature } = active;
    return pack({ schema, issuer, record, signature });
  }

  #listed(handle, buyer) {
    check(handle?.current() === true);
    const { id, record } = handle.listing;
    const offer = this.resolve(record.objects[0]);
    check(offer && record.purpose === "currency" && record.seller === offer.issuer &&
      record.unit === offer.record.take.unit && record.amount === offer.record.take.amount &&
      record.valid_until <= offer.record.valid_until && publicKey(buyer) && buyer !== record.seller);
    return Object.freeze({ ...this.quote(offer.id, offer.record.give.amount), buyer, listing: id,
      valid_until: record.valid_until });
  }

  async quoteListing(id, buyer) {
    check(graph(id) && this.#listings);
    return this.#listed(await this.#listings.currency(id, buyer), buyer);
  }

  quote(id, amount) {
    const active = this.resolve(id);
    requireLedger(active, "desk-unavailable");
    const { desk, give, take, valid_until } = active.record;
    return Object.freeze({ desk, issuer: active.issuer, offer: id, valid_until,
      give: Object.freeze({ ...give, amount }), take: Object.freeze({ ...take, amount: price(active.record, amount) }) });
  }

  #terms(r, handle) {
    const now = this.#now();
    requireLedger(clock(now) && now < r.valid_until, "expired-exchange");
    const { market, operator } = this.#world(r.desk);
    check(r.issuer !== operator && r.buyer !== operator);
    const heads = this.#pair(r, market);
    if (r.listing !== undefined) {
      const quote = this.#listed(handle, r.buyer);
      check(r.listing === quote.listing && r.offer === quote.offer &&
        r.give.amount === quote.give.amount && r.take.amount === quote.take.amount &&
        r.valid_until <= quote.valid_until);
    }
    if (r.offer === null) {
      check(r.give.funding === "balance");
    } else {
      const active = this.resolve(r.offer);
      requireLedger(active, "desk-unavailable");
      const rate = active.record;
      check(r.desk === rate.desk && r.issuer === active.issuer && r.give.unit === rate.give.unit &&
        r.give.funding === rate.give.funding && r.take.unit === rate.take.unit &&
        r.take.amount === price(rate, r.give.amount) && r.valid_until <= rate.valid_until);
    }
    return commitment("exchange-rules", heads);
  }

  async #authenticate(input, preflight) {
    const keys = ["record", "issuerSignature", "buyerSignature"];
    if (input && Object.hasOwn(input, "id")) keys.push("id");
    const signed = exact(admitted.has(input) ? { ...input } : input, keys);
    const { issuerSignature, buyerSignature } = signed;
    const record = exchange(signed.record);
    const id = commitment("currency-exchange", record);
    if (keys.length === 4) check(signed.id === id);
    const handle = record.listing === undefined ? null :
      await this.#listings?.currency(record.listing, record.buyer);
    const rules = this.#terms(record, handle);
    const active = record.offer && this.resolve(record.offer);
    check(await verifies(record.issuer, issuerSignature, "currency-exchange", record) &&
      await verifies(record.buyer, buyerSignature, "currency-exchange", record));
    if (record.offer) check(active && await verifies(record.issuer, active.signature, "currency-desk", active.record));
    if (preflight) {
      const { give, take } = record;
      const source = this.#ledger(give.unit), payment = this.#ledger(take.unit);
      check(source?.unit === give.unit && payment?.unit === take.unit);
      await Promise.all([funds(source, give.funding === "issuance" ? "issuance" : record.issuer, give.amount),
        funds(payment, record.buyer, take.amount)]);
    }
    const current = () => {
      try { return this.#terms(record, handle) === rules; } catch { return false; }
    };
    requireLedger(current(), "stale-exchange");
    const order = { id, record, issuerSignature, buyerSignature };
    Object.defineProperty(order, "current", { value: current });
    admitted.add(order);
    if (preflight) prechecked.add(order);
    return Object.freeze(order);
  }

  authorize(input) { return this.#authenticate(input, true); }

  // Only for recovery of a journaled order. Available balances may
  // already exclude held funds. This cannot prove funding for a new order.
  revalidate(input) { return this.#authenticate(input, false); }
}
