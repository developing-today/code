// Private publisher service (#32555). The runtime gets a scoped signing
// callback. It never receives a key, storage handle or registration right.
import { commitment, hex, sign, signingBytes, verifies } from "./signing.mjs";
import { identifier, publicKey } from "./stage.mjs";

const graph = s => typeof s === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(s);
const positive = n => Number.isSafeInteger(n) && n > 0;
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const domains = new Set(["intent", "proposal", "currency-call", "app-record", "app-attestation"]);
const callKinds = new Set(["balance.read", "quote", "escrow.open", "escrow.release", "escrow.refund"]);
function check(condition) {
  if (!condition) throw Error("App custody unavailable");
}

// No getters, aliases, sparse arrays, hidden fields or mutable inputs
// between authorization, signing and audit. Bound work before encoding.
function snapshot(input) {
  let nodes = 8192, chars = 262144;
  function copy(value, depth) {
    check(--nodes >= 0 && depth <= 16);
    if (typeof value === "string") {
      check((chars -= value.length) >= 0);
      return value;
    }
    if (value === null || typeof value === "boolean" || Number.isSafeInteger(value)) return value;
    const array = Array.isArray(value);
    check(value && typeof value === "object" &&
      Object.getPrototypeOf(value) === (array ? Array.prototype : Object.prototype));
    const keys = Reflect.ownKeys(value);
    check(keys.length <= nodes + 1 && (!array || keys.length === value.length + 1));
    const target = array ? [] : {};
    for (const key of keys) {
      if (array && key === "length") continue;
      const field = Object.getOwnPropertyDescriptor(value, key);
      check(typeof key === "string" && (chars -= key.length) >= 0 && key !== "__proto__" &&
        (!array || key === String(target.length)) && field?.enumerable && Object.hasOwn(field, "value"));
      target[key] = copy(field.value, depth + 1);
    }
    return Object.freeze(target);
  }
  return copy(input, 0);
}

function permits(binding, domain, body, at) {
  if (!body || Array.isArray(body) || typeof body !== "object" || !domains.has(domain)) return false;
  const { app, world, key, path } = binding;
  const matches = item => item?.app === app && item.world === world && item.key === key;
  if (domain === "currency-call") {
    return matches(body) && callKinds.has(body.kind) && publicKey(body.account) && identifier(body.unit) &&
      (body.kind === "balance.read" ? graph(body.chain_hash) : body.kind === "quote" ? graph(body.listing_id) :
        graph(body.order_id) && identifier(body.idempotency_key) && positive(body.valid_until) && body.valid_until > at);
  }
  if (domain === "app-record" || domain === "app-attestation") {
    return Object.keys(body).length === 6 && body.app === app && body.key === key &&
      body.binding === binding.id && publicKey(body.build) && graph(body.subject) &&
      positive(body.at) && body.at >= binding.at && body.at <= at;
  }
  if (!positive(body.valid_until) || body.valid_until <= at || !identifier(body.unit) ||
      !Array.isArray(body.ops) || !body.ops.length || body.ops.length > 64) return false;
  return body.ops.every(op => {
    const purchase = op?.kind === "purchase" || (op?.kind === "marketplace-order" &&
      graph(op.order_id) && graph(op.listing_id) && same(op.path, path));
    if (domain === "proposal") return (op?.kind === "transfer" || purchase) && matches(op.proposal);
    if (op?.actor?.signer !== key || op.actor.principal !== op.from || !same(op.path, path)) return false;
    if (op.kind === "grant") return op.actor.mode === "app-self" && op.from === key;
    return op.actor.mode === "delegated" && publicKey(op.from) && op.from !== key &&
      (op.kind === "charge" ? op.to === key : purchase && matches(op.proposal));
  });
}

function privateSigner(secret) {
  check(secret instanceof CryptoKey && secret.type === "private" && !secret.extractable &&
    secret.algorithm.name === "Ed25519" && same(secret.usages, ["sign"]));
  return secret;
}

const slot = (app, version) => "id.app.hosted/v1/" + app + "/" + version;
const cipher = (app, version, key, iv) => ({ name: "AES-GCM", iv, tagLength: 128,
  additionalData: signingBytes("hosted-key", { app, version, key }) });

export class AppCustody {
  #storage; #registry; #vault; #wrapping; #authorize; #now;

  constructor(storage, registry, { vault, wrappingKey, authorize, now = Date.now }) {
    check(typeof authorize === "function" && typeof now === "function" &&
      typeof registry?.resolve === "function" && typeof registry?.head === "function" &&
      typeof storage?.transactionSync === "function");
    this.#storage = storage;
    this.#registry = registry;
    this.#authorize = authorize;
    this.#now = now;
    if (wrappingKey !== undefined) {
      check(vault === undefined && wrappingKey instanceof CryptoKey && !wrappingKey.extractable &&
        wrappingKey.type === "secret" && wrappingKey.algorithm.name === "AES-GCM" &&
        wrappingKey.algorithm.length === 256 && wrappingKey.usages.length === 2 &&
        wrappingKey.usages.includes("wrapKey") && wrappingKey.usages.includes("unwrapKey"));
      this.#wrapping = wrappingKey;
    } else this.#vault = vault ?? storage;
    this.#sql(`CREATE TABLE IF NOT EXISTS app_wrapped_keys (
      app TEXT NOT NULL, version INTEGER NOT NULL, key TEXT NOT NULL UNIQUE,
      iv BLOB NOT NULL UNIQUE, ciphertext BLOB NOT NULL, PRIMARY KEY(app,version))`);
    this.#sql(`CREATE TABLE IF NOT EXISTS app_sign_attempts (
      seq INTEGER PRIMARY KEY, app TEXT NOT NULL, id TEXT NOT NULL UNIQUE, record TEXT NOT NULL)`);
    this.#sql("CREATE INDEX IF NOT EXISTS app_sign_history ON app_sign_attempts(app,seq)");
    this.#sql(`CREATE TABLE IF NOT EXISTS app_sign_results (
      id TEXT PRIMARY KEY REFERENCES app_sign_attempts(id), record TEXT NOT NULL)`);
    for (const table of ["app_wrapped_keys", "app_sign_attempts", "app_sign_results"])
      for (const op of ["UPDATE", "DELETE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS keep_${table}_${op}
        BEFORE ${op} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable app custody'); END`);
    this.signApp = this.signApp.bind(this);
  }

  #sql(query, ...args) { return this.#storage.sql.exec(query, ...args).toArray(); }

  async #open(app, version, create) {
    if (!this.#wrapping) {
      // Use only a trusted service store with native nonextractable
      // CryptoKey persistence. Never downgrade to a serialized private key.
      const name = slot(app, version);
      const vault = this.#vault;
      let saved = await vault.get(name);
      if (create && saved === undefined) {
        const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
        const key = hex(await crypto.subtle.exportKey("raw", pair.publicKey));
        await vault.transaction(async tx => {
          if (await tx.get(name) === undefined)
            await tx.put(name, { app, version, key, secret: privateSigner(pair.privateKey) });
        });
        saved = await vault.get(name);
      }
      check(saved?.app === app && saved.version === version && publicKey(saved.key));
      return { key: saved.key, secret: privateSigner(saved.secret) };
    }

    // workerd SQLite stores only an authenticated envelope. WebCrypto
    // requires an extractable source for wrapKey. Use that transient key
    // for wrapping only. All signatures use the nonextractable unwrap.
    const read = () => this.#sql("SELECT key,iv,ciphertext FROM app_wrapped_keys WHERE app=? AND version=?",
      app, version)[0];
    let saved = read();
    if (create && !saved) {
      const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
      const key = hex(await crypto.subtle.exportKey("raw", pair.publicKey));
      const iv = crypto.getRandomValues(new Uint8Array(12));
      const sealed = await crypto.subtle.wrapKey("pkcs8", pair.privateKey, this.#wrapping,
        cipher(app, version, key, iv));
      this.#storage.transactionSync(() => {
        if (!read()) this.#sql("INSERT INTO app_wrapped_keys(app,version,key,iv,ciphertext) VALUES(?,?,?,?,?)",
          app, version, key, iv.buffer, sealed);
      });
      saved = read();
    }
    check(publicKey(saved?.key) && saved.iv.byteLength === 12 && saved.ciphertext.byteLength <= 512);
    const secret = await crypto.subtle.unwrapKey("pkcs8", saved.ciphertext, this.#wrapping,
      cipher(app, version, saved.key, saved.iv), "Ed25519", false, ["sign"]);
    return { key: saved.key, secret: privateSigner(secret) };
  }

  async prepare(input) {
    const options = snapshot(input);
    const { app, version, custody } = options;
    check(graph(app) && positive(version) && ["hosted", "self-hosted"].includes(custody));
    const head = this.#registry.head(app);
    check(version === (head?.version ?? 0) + 1 && (!head || head.status === "active"));
    if (custody === "self-hosted") {
      check(Object.keys(options).length === 4 && publicKey(options.publicKey));
      return options.publicKey;
    }
    check(Object.keys(options).length === 3);
    return (await this.#open(app, version, true)).key;
  }

  async publish(input, approve, proveSelfHosted, current = () => true) {
    const fields = snapshot(input);
    const { app, version, custody } = fields;
    const names = ["action", "app", "namespace", "world", "path", "publisher", "version", "custody",
      "previous", "at", ...(custody === "self-hosted" ? ["key"] : [])];
    check(Object.keys(fields).length === names.length && names.every(name => Object.hasOwn(fields, name)));
    check(current() === true && typeof approve === "function" && fields.action === (version === 1 ? "bind" : "rotate") &&
      (custody === "hosted" ? !Object.hasOwn(fields, "key") : publicKey(fields.key)));
    const key = await this.prepare({ app, version, custody,
      ...(custody === "self-hosted" ? { publicKey: fields.key } : {}) });
    const record = Object.freeze({ ...fields, key });
    if (custody === "self-hosted") {
      check(typeof proveSelfHosted === "function" &&
        await verifies(key, await proveSelfHosted(record), "app-possession", record));
    }
    check(current() === true);
    const signature = await approve(record);
    return this.#registry.commit({ record, signature }, current);
  }

  async sign(app, domain, body) {
    const binding = this.#registry.resolve(app, "sign");
    check(binding);
    return this.signApp(app, binding.key, domain, body);
  }

  async signApp(app, key, domain, input) {
    check(graph(app) && publicKey(key) && domains.has(domain));
    const body = snapshot(input);
    const binding = this.#registry.resolve(app, "sign");
    check(binding?.custody === "hosted" && binding.key === key && binding.app === app && graph(binding.id));
    const current = at => positive(at) && at >= binding.at && permits(binding, domain, body, at) &&
      this.#authorize(binding, domain, body) === true && this.#registry.resolve(app, "sign")?.id === binding.id;
    check(current(this.#now()));
    const pair = await this.#open(app, binding.version, false);
    check(pair.key === key);

    // Commit an immutable attempt before touching the signer. A crash or
    // a failed completion write leaves a visible pending attempt. No
    // signature is ever returned before its completed row is durable.
    const at = this.#now();
    const record = { app, namespace: binding.namespace, publisher: binding.publisher, key,
      version: binding.version, binding: binding.id, at, domain, payload: commitment(domain, body),
      nonce: crypto.randomUUID() };
    const id = commitment("app-sign-attempt", record);
    this.#storage.transactionSync(() => {
      check(current(at));
      this.#sql("INSERT INTO app_sign_attempts(app,id,record) VALUES(?,?,?)", app, id, JSON.stringify(record));
    });
    let signature, verified = false;
    try {
      signature = await sign(pair.secret, domain, body);
      verified = await verifies(key, signature, domain, body);
    } finally {
      const outcome = this.#storage.transactionSync(() => {
        const completed = this.#now();
        let allowed = false;
        try { allowed = verified && completed >= at && current(completed); } catch { /* Withhold. */ }
        const state = !signature ? "failed" : allowed ? "signed" : "withheld";
        const receipt = { state, completed, signature: allowed ? signature : null,
          signatureId: signature ? commitment("app-signature", { id, signature }) : null };
        this.#sql("INSERT INTO app_sign_results(id,record) VALUES(?,?)", id, JSON.stringify(receipt));
        return state;
      });
      check(outcome === "signed");
    }
    return signature;
  }

  log(app, after = 0, limit = 64) {
    check(graph(app) && Number.isSafeInteger(after) && after >= 0 && positive(limit) && limit <= 128);
    return this.#sql(`SELECT a.seq,a.id,a.record,r.record AS result FROM app_sign_attempts a
      LEFT JOIN app_sign_results r ON r.id=a.id WHERE a.app=? AND a.seq>? ORDER BY a.seq LIMIT ?`,
    app, after, limit).map(row => Object.freeze({ seq: row.seq, id: row.id, ...JSON.parse(row.record),
      ...(row.result ? JSON.parse(row.result) : { state: "pending" }) }));
  }

  async verify(entry, body) {
    try {
      const row = snapshot(entry);
      const saved = this.log(row.app, row.seq - 1, 1)[0];
      return !!saved && commitment("app-sign-log", saved) === commitment("app-sign-log", row) &&
        await verifyHostSignature(row, body, this.#registry);
    } catch { return false; }
  }
}

export async function verifyHostSignature(entry, input, registry) {
  try {
    const row = snapshot(entry), body = snapshot(input);
    const { seq, id, state, completed, signature, signatureId, ...record } = row;
    const { app, binding, key, domain, at } = record;
    const valid = registry.asOfTime(app, completed, binding);
    return state === "signed" && positive(seq) && positive(at) && positive(completed) && completed >= at &&
      valid?.id === binding && valid.app === app && valid.key === key && valid.status === "active" &&
      valid.namespace === record.namespace && valid.publisher === record.publisher && valid.custody === "hosted" &&
      valid.version === record.version && valid.at <= at && permits(valid, domain, body, at) &&
      commitment("app-sign-attempt", record) === id && commitment(domain, body) === record.payload &&
      commitment("app-signature", { id, signature }) === signatureId && await verifies(key, signature, domain, body);
  } catch { return false; }
}
