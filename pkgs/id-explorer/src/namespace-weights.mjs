// #32463. The host authenticates the operator independently of the
// catalog. The publication is a pure public vector. Who chose that vector,
// personal social facts and their signing receipts stay in the account DB.
import { graphRecord, stableId } from "./namespace-registry.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { RANK_SIGNALS } from "./namespace-ranking.mjs";

const schema = "id.namespace.weight-policy/v1";
const encode = new TextEncoder();
const hex = bytes => Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, "0")).join("");
const unhex = value => Uint8Array.from(value.match(/../g), pair => parseInt(pair, 16));
const graphId = value => typeof value === "string" && stableId.test(value);
const key = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const actor = who => who === "operator" || validPersonID(who);
const objectKind = kind => kind === null || (typeof kind === "string" && /^[a-z][a-z0-9 ._-]{0,63}$/.test(kind));
const equal = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const message = event => encode.encode(schema + "\n" + JSON.stringify(event));

function check(ok) {
  if (!ok) throw Error("Invalid namespace weights");
}

function fields(obj, allowed) {
  check(obj && [Object.prototype, null].includes(Object.getPrototypeOf(obj)));
  for (const name of Reflect.ownKeys(obj)) {
    const field = Object.getOwnPropertyDescriptor(obj, name);
    check(allowed.includes(name) && field.enumerable && Object.hasOwn(field, "value"));
  }
}

function vector(input) {
  fields(input, RANK_SIGNALS);
  const out = {};
  for (const name of RANK_SIGNALS) {
    if (!Object.hasOwn(input, name)) continue;
    const weight = input[name];
    check(Number.isSafeInteger(weight) && !Object.is(weight, -0) && Math.abs(weight) <= 1_000_000);
    out[name] = weight;
  }
  return Object.freeze(out);
}

// Versioned bounded integer defaults. With all features in [0,1000],
// own objects dominate all other positive defaults combined. Delegation
// is more informative for code, graph links for text, and usage for data.
export function defaultWeights(kind = null) {
  check(objectKind(kind));
  const base = { own: 10000, verifiedTrusted: 1000, delegated: 720, trustedFriend: 500,
    friend: 250, contact: 120, uniqueUsers: 360, delegateFriend: 180, nameLength: 40,
    age: 120, edits: 80, recency: 90, recentEdits: 60, reverts: -200, comments: 70,
    links: 160, version: 40, date: 35, lookalike: -600, disputed: -500, dormant: -300 };
  if (kind === "roc fn") base.delegated *= 2;
  if (kind === "text") base.links *= 2;
  if (kind === "data") base.uniqueUsers *= 2;
  return vector(base);
}

function policy(input) {
  fields(input, ["schema", "operator", "actor", "kind", "previous", "values"]);
  check(input.schema === schema && key(input.operator) && actor(input.actor) && objectKind(input.kind) &&
    (input.previous === null || graphId(input.previous)));
  return Object.freeze({ schema, operator: input.operator, actor: input.actor, kind: input.kind,
    previous: input.previous, values: vector(input.values) });
}

export async function signWeights(privateKey, input) {
  const event = policy({ ...input, schema });
  return { event, signature: hex(await crypto.subtle.sign("Ed25519", privateKey, message(event))) };
}

async function verify(signed, issuer) {
  fields(signed, ["event", "signature"]);
  const event = policy(signed.event), signature = signed.signature;
  check(key(issuer) && typeof signature === "string" && /^[a-f0-9]{128}$/.test(signature));
  const publicKey = await crypto.subtle.importKey("raw", unhex(issuer), "Ed25519", false, ["verify"]);
  check(await crypto.subtle.verify("Ed25519", publicKey, unhex(signature), message(event)));
  return Object.freeze({ event, signature });
}

function publicRecord(kind, values) {
  const document = { schema: "id.namespace.weights/v1", kind, values };
  const version = graphRecord(document).id;
  return { document, version };
}

export class NamespaceWeights {
  #authority;
  #operator;
  #userKey;

  constructor(authority, { operator, userKey }) {
    check(key(operator) && typeof userKey === "function");
    this.#authority = authority;
    this.#operator = operator;
    this.#userKey = userKey;
    const { sql } = authority;
    sql(`CREATE TABLE IF NOT EXISTS ranking_weight_policies(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, operator TEXT NOT NULL,
      actor TEXT NOT NULL, kind TEXT NOT NULL, signed TEXT NOT NULL)`);
    sql("CREATE INDEX IF NOT EXISTS ranking_weight_head ON ranking_weight_policies(operator,actor,kind,seq)");
    sql("CREATE TABLE IF NOT EXISTS ranking_public_weights(id TEXT PRIMARY KEY, document TEXT NOT NULL)");
    for (const table of ["ranking_weight_policies", "ranking_public_weights"])
      for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS immutable_${table}_${op}
        BEFORE ${op} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable weight history'); END`);
  }

  #latest(who, kind) {
    return this.#authority.sql(`SELECT id,signed FROM ranking_weight_policies
      WHERE operator=? AND actor=? AND kind=? ORDER BY seq DESC LIMIT 1`, this.#operator, who, kind ?? "")[0] ?? null;
  }

  #issuer(who) {
    return who === "operator" ? this.#operator : this.#userKey(who);
  }

  async commit(input) {
    const issuer = this.#issuer(input.event.actor);
    const signed = await verify(input, issuer);
    const { actor: who, kind, previous, operator } = signed.event;
    const id = graphRecord({ schema: "id.namespace.signed-weights/v1", signed }).id;
    return this.#authority.atomic(() => {
      check(operator === this.#operator && this.#issuer(who) === issuer &&
        (this.#latest(who, kind)?.id ?? null) === previous);
      this.#authority.sql("INSERT INTO ranking_weight_policies(id,operator,actor,kind,signed) VALUES(?,?,?,?,?)",
        id, operator, who, kind ?? "", JSON.stringify(signed));
      return id;
    });
  }

  // Prepare once before the host's resolution. Re-read synchronously
  // inside its final eligibility check, including key and policy changes.
  async prepare(reader, kind = null, guard = () => {}) {
    check((reader === null || validPersonID(reader)) && objectKind(kind));
    guard();
    const scopes = ["operator", ...(reader ? [reader] : [])]
      .flatMap(who => (kind === null ? [null] : [null, kind]).map(k => [who, k]));
    const capture = () => scopes.map(([who, k]) => ({ row: this.#latest(who, k), issuer: this.#issuer(who) }));
    const before = capture(), selected = { ...defaultWeights(kind) };
    for (const [i, { row, issuer }] of before.entries()) {
      if (!row) continue;
      const signed = await verify(JSON.parse(row.signed), issuer);
      const { event } = signed;
      check(event.actor === scopes[i][0] && event.kind === scopes[i][1] && event.operator === this.#operator &&
        graphRecord({ schema: "id.namespace.signed-weights/v1", signed }).id === row.id);
      Object.assign(selected, event.values);
    }
    const values = vector(selected), { document, version } = publicRecord(kind, values);
    const weights = Object.freeze({ version, values });
    const current = (who, k) => {
      guard();
      check(who === reader && k === kind && equal(capture(), before) && this.published(version));
      return weights;
    };
    return this.#authority.atomic(() => {
      // Permission can change while a signed overlay is being verified.
      guard();
      this.#authority.sql("INSERT OR IGNORE INTO ranking_public_weights VALUES(?,?)", version, JSON.stringify(document));
      current(reader, kind);
      return current;
    });
  }

  // By-ID public lookup. Never accepts a subject or exposes private
  // policy records. Historical traces retain the same immutable vector.
  published(version) {
    return published(this.#authority, version);
  }

  response(version) {
    return publicResponse(this.published(version));
  }
}

// A version is an immutable graph ID, never an account selector. Only the
// prepared vector can leave the catalog, including on an authenticated read.
export const weightsPath = "/try/graph/weights/";
const miss = () => new Response(null, { status: 404, headers: { "Cache-Control": "no-store" } });

export function weightVersion(url) {
  if (url.search || !url.pathname.startsWith(weightsPath)) return null;
  const version = url.pathname.slice(weightsPath.length);
  return graphId(version) ? version : null;
}

export function checkWeightRequest(request) {
  if (request.method !== "GET" && request.method !== "HEAD")
    return new Response(null, { status: 405, headers: { Allow: "GET, HEAD", "Cache-Control": "no-store" } });
  return weightVersion(new URL(request.url)) ? null : miss();
}

// Both the catalog and independent readers check the complete published
// vector, including the exact canonical bytes of the graph record.
export function verifyPublishedWeights(text, version, expectedKind) {
  const { kind, values } = JSON.parse(text);
  check(objectKind(kind) && (expectedKind === undefined || kind === expectedKind));
  const result = publicRecord(kind, vector(values));
  check(Object.keys(result.document.values).length === RANK_SIGNALS.length &&
    result.version === version && JSON.stringify(result.document) === text);
  return Object.freeze(result.document);
}

function published(authority, version) {
  if (!graphId(version)) return null;
  const row = authority.sql("SELECT document FROM ranking_public_weights WHERE id=?", version)[0];
  if (!row) return null;
  return verifyPublishedWeights(row.document, version);
}

function publicResponse(doc, head = false) {
  if (!doc) return miss();
  const headers = {
    "Content-Type": "application/json",
    "Cache-Control": "public, max-age=31536000, immutable",
    "X-Content-Type-Options": "nosniff",
    "Access-Control-Allow-Origin": "*",
  };
  return new Response(head ? null : JSON.stringify(doc), { headers });
}

export function readPublishedWeights(request, authority) {
  const error = checkWeightRequest(request);
  if (error) return error;
  try {
    // A new catalog may not have prepared any ranking yet. A public
    // lookup must never create a table or synthesize an override.
    if (!authority.sql("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='ranking_public_weights'").length)
      return miss();
    const version = weightVersion(new URL(request.url));
    return publicResponse(published(authority, version), request.method === "HEAD");
  } catch {
    return new Response(null, { status: 503, headers: { "Cache-Control": "no-store" } });
  }
}
