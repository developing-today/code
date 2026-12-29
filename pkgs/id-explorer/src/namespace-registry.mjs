// The trusted account service issues automatic primary claims. The graph
// stores public copies only when the owner uses a public name.
import { descriptor, digest } from "../graph/pack.mjs";
import { catalogRoot } from "./namespace-state.mjs";
import { validPersonID } from "./linked-ids.mjs";

const utf8 = new TextEncoder();
const hex = buffer => Array.from(new Uint8Array(buffer), b => b.toString(16).padStart(2, "0")).join("");
const unhex = text => Uint8Array.from(text.match(/../g), byte => parseInt(byte, 16));
const signedBytes = event => utf8.encode("id.namespace.receipt/v1\n" + JSON.stringify(event));
const isHome = key => typeof key === "string" && /^[0-9a-f]{64}$/.test(key);
export const stableId = /^content\/raw-blake3-256\.[0-9a-f]{64}$/;

export function graphRecord(value) {
  const bytes = utf8.encode(JSON.stringify(value));
  const file = { kind: "file", format: "record", label: value.schema, sources: [], hash: digest(bytes), size: bytes.length };
  return { id: descriptor(file), file, bytes };
}

export function primaryGenesis(home, creator) {
  if (!isHome(home) || !validPersonID(creator)) throw new Error("Invalid primary principal");
  return graphRecord({ schema: "id.namespace.genesis/v1", home, creator, primary: true });
}

export function namedGenesis(home, creator, nonce) {
  if (!isHome(home) || !validPersonID(creator) || !isHome(nonce)) throw new Error("Invalid namespace genesis");
  return graphRecord({ schema: "id.namespace.genesis/v1", home, creator, primary: false, nonce });
}

// The existing account signer can attest this exact claim shape only.
// The immutable owner authority is the claimant's primary graph genesis.
function namedEvent(home, namespace, values) {
  const { actor, raw, normalized, skeleton, claimClass, verification, classification, timestamp } = values;
  if (!isHome(home) || !validPersonID(actor) || typeof namespace !== "string" || !stableId.test(namespace) ||
      ![raw, normalized, skeleton].every(value => typeof value === "string" && value.length) ||
      !["public", "internal", "private"].includes(classification) ||
      !(claimClass === "standard" ? verification == null :
        claimClass === "verified" && typeof verification === "string" && stableId.test(verification)) ||
      !Number.isSafeInteger(timestamp) || timestamp < 0) throw new Error("Invalid named claim");
  return {
    schema: "id.namespace.claim/v1", namespace, actor, authority: primaryGenesis(home, actor).id,
    raw, normalized, skeleton, claimClass, ...(claimClass === "verified" ? { verification } : {}),
    classification, timestamp, home,
  };
}

function primaryEvent(home, actor, timestamp) {
  const namespace = primaryGenesis(home, actor).id;
  return {
    schema: "id.namespace.claim/v1", namespace, actor, authority: "account-registration",
    raw: actor, normalized: actor, claimClass: "primary", timestamp, home,
  };
}

// The trusted key comes from the account authority, independently of the
// event and receipt. A valid signature alone never establishes a home.
async function verifyReceipt(claim, trustedHome, expected) {
  try {
    const { event, receipt } = claim;
    if (Object.keys(claim).length !== 3 || Object.keys(receipt).length !== 3 ||
        claim.schema !== "id.namespace.provenance/v1" || !isHome(trustedHome) || receipt.algorithm !== "Ed25519" || receipt.issuer !== trustedHome ||
        typeof receipt.signature !== "string" || !/^[0-9a-f]{128}$/.test(receipt.signature) ||
        !Number.isSafeInteger(event.timestamp) || event.timestamp < 0 ||
        JSON.stringify(event) !== JSON.stringify(expected(event))) return false;
    const key = await crypto.subtle.importKey("raw", unhex(trustedHome), "Ed25519", false, ["verify"]);
    return await crypto.subtle.verify("Ed25519", key, unhex(receipt.signature), signedBytes(event));
  } catch { return false; }
}

export function verifyPrimaryClaim(claim, trustedHome) {
  return verifyReceipt(claim, trustedHome, event => primaryEvent(trustedHome, event.actor, event.timestamp));
}

export function verifyNamedClaim(claim, trustedHome) {
  return verifyReceipt(claim, trustedHome, event => namedEvent(trustedHome, event.namespace, event));
}

function actionFields({ action, chain, member, classification, key, timestamp }) {
  const id = value => typeof value === "string" && stableId.test(value);
  return id(action) && id(chain) && (member === null || id(member)) &&
    ["public", "internal", "private"].includes(classification) && isHome(key) &&
    Number.isSafeInteger(timestamp) && timestamp >= 0;
}

export async function verifyActionReceipt(claim, home) {
  if (!claim?.event || !actionFields(claim.event)) return false;
  return verifyReceipt(claim, home, event => ({
    schema: "id.namespace.authorization/v1", home, action: event.action, chain: event.chain,
    member: event.member, classification: event.classification, key: event.key, timestamp: event.timestamp,
    ...(event.underDispute === true ? { underDispute: true } : {}),
  }));
}

async function signClaim(home, key, event) {
  const signature = hex(await crypto.subtle.sign("Ed25519", key, signedBytes(event)));
  const receipt = { algorithm: "Ed25519", issuer: home, signature };
  return { schema: "id.namespace.provenance/v1", event, receipt };
}

// Read only the public verification key. Missing evidence must never
// trigger key generation or signing during an enrollment inventory.
export function readPrimaryHome(sql) {
  const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
  return isHome(home) ? home : null;
}

export async function verifyPrimaryRecord(actor, record, home) {
  if (!isHome(home)) throw new Error("Restore the original namespace signer");
  const claim = JSON.parse(record.claim);
  const genesis = primaryGenesis(home, actor), proof = graphRecord(claim);
  if (claim.event.actor !== actor || record.id !== genesis.id || proof.id !== record.claim_id ||
      digest(new Uint8Array(record.genesis)) !== genesis.file.hash || !await verifyPrimaryClaim(claim, home)) {
    throw new Error("Invalid primary namespace evidence");
  }
  return { genesis, proof, claim };
}

export class NamespaceAuthority {
  constructor(storage) {
    this.sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
    this.atomic = fn => storage.transactionSync(fn);
    this.sql(`CREATE TABLE IF NOT EXISTS namespace_signer(
      slot INTEGER PRIMARY KEY CHECK(slot=1), home TEXT NOT NULL, secret BLOB NOT NULL)`);
    this.sql(`CREATE TABLE IF NOT EXISTS primary_namespaces(
      actor TEXT PRIMARY KEY, id TEXT UNIQUE NOT NULL, genesis BLOB NOT NULL,
      claim_id TEXT UNIQUE NOT NULL, claim TEXT NOT NULL)`);
    this.sql(`CREATE TRIGGER IF NOT EXISTS immutable_primary_update BEFORE UPDATE ON primary_namespaces
      BEGIN SELECT RAISE(ABORT,'permanent primary namespace'); END`);
    this.sql(`CREATE TRIGGER IF NOT EXISTS immutable_primary_delete BEFORE DELETE ON primary_namespaces
      BEGIN SELECT RAISE(ABORT,'permanent primary namespace'); END`);
  }

  async #signer() {
    const load = () => this.sql("SELECT home,secret FROM namespace_signer WHERE slot=1")[0];
    let saved = load();
    // The first immutable receipt pins the home across restarts. A partial
    // restore must not silently start a second set of primary roots.
    const first = this.sql("SELECT claim FROM primary_namespaces LIMIT 1")[0];
    if (first && (!saved || JSON.parse(first.claim).event.home !== saved.home))
      throw new Error("Restore the original namespace signer");
    if (!saved) {
      const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
      const home = hex(await crypto.subtle.exportKey("raw", pair.publicKey));
      const secret = await crypto.subtle.exportKey("pkcs8", pair.privateKey);
      // Competing creations always re-read the winner after the await.
      this.sql("INSERT OR IGNORE INTO namespace_signer VALUES(1,?,?)", home, secret);
      saved = load();
    }
    const key = await crypto.subtle.importKey("pkcs8", saved.secret, "Ed25519", false, ["sign"]);
    return { home: saved.home, key };
  }

  // A private catalog attestation commits to the exact actor proof and
  // grant ancestry reviewed for this act. Only a committed action is live.
  async attestAction(action, chain, member, classification, key, at, disputed = false) {
    const { home, key: signer } = await this.#signer();
    const event = { schema: "id.namespace.authorization/v1", home, action, chain,
      member, classification, key, timestamp: at, ...(disputed ? { underDispute: true } : {}) };
    if (!actionFields(event)) throw new Error("Invalid namespace authorization");
    return signClaim(home, signer, event);
  }

  // Private, domain-separated publication of this catalog's public
  // state. Never give the registry, a mirror or a client the home key.
  async signHomeState(current) {
    const fields = ["schema", "registry", "home", "namespace", "proof", "owner", "era", "raw", "normalized",
      "classification", "claimClass", "sequence", "previous", "issued", "expires", "active"];
    const value = JSON.parse(JSON.stringify(current));
    const graphId = id => typeof id === "string" && stableId.test(id);
    const principal = id => validPersonID(id) ||
      (typeof id === "string" && id.startsWith("group:") && graphId(id.slice(6)));
    if (!value || Object.keys(value).length !== fields.length || !fields.every((key, i) => Object.keys(value)[i] === key) ||
        value.schema !== "id.namespace.home/v1" || typeof value.active !== "boolean" ||
        ![value.registry, value.namespace, value.proof, value.era].every(graphId) ||
        !principal(value.owner) || value.classification !== "public" ||
        !Number.isSafeInteger(value.sequence) || value.sequence < 1 ||
        !(value.sequence === 1 ? value.previous === null && value.active : graphId(value.previous)) ||
        !Number.isSafeInteger(value.issued) || !Number.isSafeInteger(value.expires) ||
        value.expires - value.issued > 30 * 86400000) throw new Error("Invalid registry state");
    const { home, key } = await this.#signer();
    const check = () => {
      const root = catalogRoot(this.sql, value.namespace);
      const table = root?.claimClass === "primary" ? "primary_namespaces" : "named_namespace_claims";
      const row = root && this.sql("SELECT claim_id,claim FROM " + table + " WHERE id=?", value.namespace)[0];
      const event = row && JSON.parse(row.claim).event;
      const now = Date.now();
      if (!event || home !== value.home || event.home !== home || row.claim_id !== value.proof ||
          event.namespace !== value.namespace || event.timestamp > value.issued || value.issued > now ||
          value.expires <= now || root.classification !== "public" || root.claimClass !== value.claimClass ||
          root.owner !== value.owner || root.era !== value.era ||
          (value.active && (root.freeze === "full" || !root.raw)) ||
          value.raw !== (root.raw ?? event.raw) || value.normalized !== (root.normalized ?? event.normalized) ||
          this.sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home !== home)
        throw new Error("Registry state changed");
    };
    check();
    const signature = hex(await crypto.subtle.sign("Ed25519", key,
      utf8.encode("id.namespace.home/v1\n" + JSON.stringify(value))));
    check();
    return signature;
  }

  async #prepare(actor) {
    if (!validPersonID(actor)) throw new Error("Invalid account");
    const { home, key } = await this.#signer();
    const event = primaryEvent(home, actor, Date.now());
    const claim = await signClaim(home, key, event);
    if (!await verifyPrimaryClaim(claim, home)) throw new Error("Invalid namespace signer");
    return { home, values: [actor, event.namespace, primaryGenesis(home, actor).bytes.buffer,
      graphRecord(claim).id, JSON.stringify(claim)] };
  }

  // Private catalog operation. This produces a proposal for a checked
  // transaction. Only the unique committed row establishes ownership.
  async namedReceipt(actor, name, decision, timestamp) {
    const { home, key } = await this.#signer();
    const genesis = namedGenesis(home, actor, hex(crypto.getRandomValues(new Uint8Array(32))));
    const event = namedEvent(home, genesis.id, { ...name, ...decision, actor, timestamp });
    if (this.sql("SELECT id FROM primary_namespaces WHERE actor=?", actor)[0]?.id !== event.authority)
      throw new Error("Invalid primary authority");
    const claim = await signClaim(home, key, event);
    if (!await verifyNamedClaim(claim, home)) throw new Error("Invalid namespace signer");
    return { genesis, proof: graphRecord(claim), claim };
  }

  #insert({ home, values }) {
    if (this.sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home !== home)
      throw new Error("Invalid namespace signer");
    return this.sql(`INSERT INTO primary_namespaces VALUES(?,?,?,?,?)
      ON CONFLICT(actor) DO NOTHING RETURNING actor`, ...values).length === 1;
  }

  // Sign outside SQLite. The synchronous binding callback uses this same
  // catalog and returns the actual account, which can be a competing
  // Google sign-in's winner. Never install the losing candidate's root.
  async register(actor, bind) {
    const prepared = await this.#prepare(actor);
    return this.atomic(() => {
      const publisher = bind(actor);
      if (!validPersonID(publisher)) throw new Error("Invalid account binding");
      if (publisher === actor && !this.#insert(prepared)) throw new Error("Account already enrolled");
      return publisher;
    });
  }

  async primary(actor) {
    if (!validPersonID(actor)) throw new Error("Invalid account");
    const load = () => this.sql("SELECT * FROM primary_namespaces WHERE actor=?", actor)[0];
    let record = load();
    if (!record) {
      this.#insert(await this.#prepare(actor));
      record = load();
    }
    return verifyPrimaryRecord(actor, record, readPrimaryHome(this.sql));
  }
}

export const NAMESPACE_TABLES = [
  `CREATE TABLE IF NOT EXISTS graph_namespaces(
    id TEXT PRIMARY KEY, owner TEXT NOT NULL, home TEXT NOT NULL,
    raw TEXT NOT NULL, normalized TEXT UNIQUE NOT NULL, claim_class TEXT NOT NULL,
    claim_id TEXT NOT NULL, created INTEGER NOT NULL, visibility TEXT NOT NULL,
    CHECK(claim_class!='primary' OR (normalized=owner AND raw=owner)))`,
  "CREATE UNIQUE INDEX IF NOT EXISTS one_primary ON graph_namespaces(owner) WHERE claim_class='primary'",
  `CREATE TRIGGER IF NOT EXISTS permanent_namespace BEFORE DELETE ON graph_namespaces
    BEGIN SELECT RAISE(ABORT,'namespace IDs cannot be reused'); END`,
  `CREATE TRIGGER IF NOT EXISTS stable_namespace BEFORE UPDATE ON graph_namespaces
    WHEN OLD.id!=NEW.id OR OLD.home!=NEW.home OR OLD.claim_class='primary' OR NEW.claim_class='primary'
    BEGIN SELECT RAISE(ABORT,'immutable namespace identity'); END`,
];

// Only authenticated account-service records may enter the trusted projection.
// The imported graph's objects table has no authority to insert registry rows.
export async function publishPrimary(db, authority, actor, requested, check) {
  const { genesis, proof, claim: { event } } = await authority.primary(actor);
  check(requested === actor || requested === genesis.id, "You can only move names under your own ID", 403);
  const existing = await db.prepare("SELECT * FROM graph_namespaces WHERE id=?").bind(genesis.id).first();
  if (existing) {
    check(existing.owner === actor && existing.claim_class === "primary" && existing.home === event.home &&
      existing.claim_id === proof.id && existing.visibility === "unlisted", "Inconsistent primary namespace", 503);
    return { id: genesis.id, owner: actor, claimId: proof.id };
  }
  const batch = [];
  for (const { id, file, bytes } of [genesis, proof]) {
    batch.push(db.prepare(
      "INSERT OR IGNORE INTO objects(id,body,hash,actor,created) VALUES(?,?,?,?,?)",
    ).bind(id, JSON.stringify(file), file.hash, actor, event.timestamp));
    batch.push(db.prepare("INSERT OR IGNORE INTO blobs(hash,size,data) VALUES(?,?,?)")
      .bind(file.hash, bytes.length, bytes.buffer));
  }
  batch.push(db.prepare(
    `INSERT INTO graph_namespaces(id,owner,home,raw,normalized,claim_class,claim_id,created,visibility)
      VALUES(?,?,?,?,?,'primary',?,?,'unlisted') ON CONFLICT(id) DO NOTHING`,
  ).bind(genesis.id, actor, event.home, event.raw, event.normalized, proof.id, event.timestamp));
  // A legacy public-ID namespace is already owner-only. Preserve all
  // historical sequence numbers rather than replaying old writes.
  batch.push(db.prepare(`UPDATE graph_names SET namespace=?1 WHERE namespace=?2 AND EXISTS(
    SELECT 1 FROM graph_namespaces WHERE id=?1 AND owner=?2 AND claim_class='primary' AND claim_id=?3)`)
    .bind(genesis.id, actor, proof.id));
  await db.batch(batch);
  return { id: genesis.id, owner: actor, claimId: proof.id };
}

// A ledger unit is a separate DO. Its configured operator must use the
// catalog's one primary root, even before that operator signs in. This
// private DO request is never forwarded from a public Worker route.
export const internalPrimary = "/internal/namespace/ledger-primary";

export async function operatorClaim(request, env, authority) {
  const url = new URL(request.url);
  const unit = url.searchParams.get("unit"), key = url.searchParams.get("key");
  const actor = url.searchParams.get("actor");
  const policy = unit && Object.hasOwn(env.LEDGER_UNITS ?? {}, unit) && env.LEDGER_UNITS[unit];
  if (request.method !== "POST" || url.origin !== "https://namespace.internal" ||
      url.pathname !== internalPrimary || !validPersonID(actor) || !policy ||
      actor !== "u-" + policy.operator || !isHome(key) || policy.authority !== key) {
    return new Response(null, { status: 403 });
  }
  const { claim } = await authority.primary(actor);
  return Response.json(claim, { headers: { "cache-control": "no-store" } });
}

export function operatorAuthority({ accountStore, unit, authorityKey }, path) {
  const unitHash = digest(utf8.encode("id.ledger/unit/v1\n" + JSON.stringify(unit))).split(".").at(-1);
  if (!accountStore || typeof unit !== "string" || !/^[a-zA-Z0-9_.:-]{1,128}$/.test(unit) ||
      !isHome(authorityKey) || !path.startsWith("ledger/" + unitHash + "/") ||
      !/^ledger\/[a-f0-9]{64}\/[1-9][0-9]*$/.test(path)) return null;
  return {
    async primary(actor) {
      const catalog = accountStore.get(accountStore.idFromName("catalog"));
      const query = new URLSearchParams({ unit, actor, key: authorityKey });
      const response = await catalog.fetch("https://namespace.internal" + internalPrimary + "?" + query, { method: "POST" });
      if (!response.ok) throw new Error("Operator account authority unavailable");
      // Trust comes from the private STORE binding, not from any caller-
      // selected origin, signature or public graph entry.
      const claim = await response.json();
      const home = claim?.event?.home;
      if (claim?.event?.actor !== actor || !await verifyPrimaryClaim(claim, home)) {
        throw new Error("Invalid operator account receipt");
      }
      return { genesis: primaryGenesis(home, actor), proof: graphRecord(claim), claim };
    },
  };
}
