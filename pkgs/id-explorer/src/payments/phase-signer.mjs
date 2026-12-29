// #32569. Private standard client setup. Credentials, the live account
// resolver and LedgerCore handles belong to the authenticated host. The
// two switches allow acknowledgments only. No spending or order domain
// is exposed to an app or to a visitor.
import { graphId } from "./evidence.mjs";
import { isPhaseReview, phaseMessage } from "./phase-verify.mjs";
import { commitment, verifies } from "./signing.mjs";
import { publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "phase-signer-unavailable");
const freeze = Object.freeze;
const same = (a, b) => commitment("phase-value", a) === commitment("phase-value", b);
const time = value => Number.isSafeInteger(value) && value >= 0;

function fields(input, required, optional = []) {
  check(input && Object.getPrototypeOf(input) === Object.prototype &&
    required.every(key => Object.hasOwn(input, key)) && Reflect.ownKeys(input).every(key => {
      const d = Object.getOwnPropertyDescriptor(input, key);
      return (required.includes(key) || optional.includes(key)) && d.enumerable && Object.hasOwn(d, "value");
    }));
  return freeze({ ...input });
}

function preferences(storage, user, current, sign, now) {
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  sql(`CREATE TABLE IF NOT EXISTS phase_preferences(
    account TEXT NOT NULL, revision TEXT PRIMARY KEY, previous TEXT NOT NULL,
    data TEXT NOT NULL, UNIQUE(account,previous))`);
  for (const verb of ["UPDATE", "DELETE"])
    sql(`CREATE TRIGGER IF NOT EXISTS phase_preferences_no_${verb} BEFORE ${verb} ON phase_preferences
      BEGIN SELECT RAISE(ABORT,'immutable phase preference'); END`);
  sql(`CREATE TRIGGER IF NOT EXISTS phase_preferences_append BEFORE INSERT ON phase_preferences
    WHEN EXISTS(SELECT 1 FROM phase_preferences WHERE revision=NEW.revision)
      OR NEW.previous<>COALESCE((SELECT revision FROM phase_preferences WHERE account=NEW.account
        ORDER BY rowid DESC LIMIT 1),'')
    BEGIN SELECT RAISE(ABORT,'stale phase preference'); END`);
  const head = () => sql(`SELECT revision,previous,data FROM phase_preferences
    WHERE account=? ORDER BY rowid DESC LIMIT 1`, user)[0];
  const live = state => {
    check(current(user));
    requireLedger((head()?.revision ?? null) === state.revision, "stale-phase-preference");
  };
  const settings = async () => {
    check(current(user));
    const row = head();
    if (!row) return freeze({ user, world: true, personal: false, revision: null });
    const signed = fields(JSON.parse(row.data), ["record", "signature"]);
    const record = fields(signed.record, ["user", "previous", "at", "world", "personal"]);
    check(record.user === user && time(record.at) && typeof record.world === "boolean" &&
      typeof record.personal === "boolean" && (record.previous === null || graphId(record.previous)) &&
      row.previous === (record.previous ?? "") && commitment("phase-preference", signed) === row.revision &&
      await verifies(user, signed.signature, "phase-preference", record));
    const state = freeze({ user, world: record.world, personal: record.personal, revision: row.revision });
    live(state);
    return state;
  };
  async function save(previous, values) {
    const expected = fields(previous, ["user", "world", "personal", "revision"]);
    const { world, personal } = fields(values, ["world", "personal"]);
    check(expected.user === user && typeof world === "boolean" && typeof personal === "boolean");
    const state = await settings();
    requireLedger(same(expected, state), "stale-phase-preference");
    const at = now();
    check(time(at));
    const record = freeze({ user, previous: state.revision, at, world, personal });
    live(state);
    const signature = await sign(user, "phase-preference", record);
    check(await verifies(user, signature, "phase-preference", record));
    const signed = { record, signature };
    const revision = commitment("phase-preference", signed);
    return storage.transactionSync(() => {
      live(state);
      sql("INSERT INTO phase_preferences VALUES(?,?,?,?)", user, revision, record.previous ?? "", JSON.stringify(signed));
      return freeze({ user, world, personal, revision });
    });
  }
  return { settings, save, live };
}

// Read through the authenticated ledger again. A branded review alone
// does not establish that its authority, digest or party is still current.
async function evidence(ledger, review, options) {
  const { unit, tx_id, digest, authority, account, action } = review;
  const value = await ledger.verify(tx_id);
  const record = value?.record;
  check(record?.unit === unit && record.tx_id === tx_id && record.status === "settled" &&
    record.authority === authority && commitment("outputs", record) === digest &&
    value.digest === digest && same(record.receipt, review.policy) &&
    record.receipt.parties.includes(account) && await verifies(authority, value.signature, "outputs", record));
  const row = value.receipts.find(item => item.account === account);
  check(row);
  const contest = value.contests.find(item => item.record.detail.record.account === account);
  if (action === "after") check(!row.contested && !contest && !value.reversed_by);
  const event = action === "after" ? row.evidence : contest;
  if (!event) return null;
  const { record: entry, signature, hash } = event;
  const proof = entry.detail.record;
  check(entry.authority === authority && entry.unit === unit && entry.tx_id === tx_id &&
    entry.state === action && proof.unit === unit && proof.tx_id === tx_id && proof.digest === digest &&
    proof.account === account && proof.next_intent === options.next_intent && proof.rationale === options.rationale &&
    commitment("entry", { record: entry, signature }) === hash &&
    await verifies(authority, signature, "event", entry) &&
    await verifies(account, entry.detail.signature, action, proof));
  return event;
}

export async function setupPhaseSigner(storage, {
  user, sign, active, signal, world, ledger, now = Date.now, approveNext, verifyResults,
}) {
  check(publicKey(user) && typeof sign === "function" && typeof active === "function" && typeof ledger === "function");
  const hosted = world?.account, worldId = world?.id;
  if (world) check(publicKey(hosted) && hosted !== user && graphId(worldId) && Array.isArray(world.backends));
  const current = account => !signal?.aborted && active(user, null) === true &&
    (account === user || (world && account === hosted && world.account === hosted && world.id === worldId &&
      active(account, worldId) === true));
  check(current(user));
  // Only a backend present at init can sign for this world. Losing all of
  // them never falls back to the logged-in user's key.
  const available = backend => {
    try {
      return world.backends.includes(backend) && typeof backend.sign === "function" && backend.online() === true;
    } catch { return false; }
  };
  const online = world && current(hosted) ? world.backends.filter(available) : [];
  const prefs = preferences(storage, user, current, sign, now);
  async function source(account, automatic) {
    check(current(account));
    const state = await prefs.settings();
    if (automatic && !(account === user ? state.personal : state.world)) return null;
    const backend = account === hosted ? online.find(available) : null;
    if (account === hosted && !backend) {
      check(automatic);
      return null;
    }
    const live = () => {
      prefs.live(state);
      check(current(account) && (!backend || available(backend)));
    };
    return { live, async signRecord(domain, record) {
      live();
      const signature = backend ? await backend.sign(domain, record) : await sign(user, domain, record);
      check(await verifies(account, signature, domain, record));
      live();
      return signature;
    } };
  }

  async function submit(review, input, automatic) {
    check(isPhaseReview(review));
    const { account, action, unit, policy, tx_id, digest } = review;
    const options = fields(input, [], ["next_intent", "rationale"]);
    if (automatic && (action !== "after" || !review.matches)) return null;
    check(action === "after" || action === "contest");
    const next = action === "after" && policy.class === "B";
    if (automatic && next && !options.next_intent) return null;
    const allowed = () => {
      if (next) check(graphId(options.next_intent) && approveNext?.(review, options.next_intent) === true);
    };
    check(action === "after" ? review.matches && policy.class !== "C" && !Object.hasOwn(options, "rationale") :
      !Object.hasOwn(options, "next_intent"));
    if (!next) check(!Object.hasOwn(options, "next_intent"));
    const key = await source(account, automatic);
    if (!key) return null;
    const service = await ledger(unit);
    check(service?.unit === unit);
    const existing = await evidence(service, review, options);
    key.live();
    if (existing) return existing;
    const at = now();
    check(time(at) && Number.isSafeInteger(at + 300_000));
    const nonce = commitment("phase-request", { account, action, unit, tx_id, digest, ...options });
    const record = phaseMessage(review, { ...options,
      idempotency_key: "phase-" + nonce.split(".").at(-1), valid_until: at + 300_000 });
    allowed();
    const signature = await key.signRecord(action, record);
    const replay = await evidence(service, review, options);
    if (replay) { key.live(); return replay; }
    allowed();
    key.live();
    check(now() < record.valid_until);
    try {
      await service[action]({ record, signature });
    } catch (error) {
      // The authority may have accepted the same receipt from another
      // session or committed locally just before a lost response.
      const committed = await evidence(service, review, options);
      key.live();
      if (!committed) throw error;
      return committed;
    }
    const saved = await evidence(service, review, options);
    key.live();
    check(saved);
    return saved;
  }

  // This produces only the resumer's receipt. The separate contract-order
  // signature and the book's own receipt check are still required.
  async function receipt(book, id, account) {
    const key = await source(account, true);
    if (!key) return null;
    const raw = fields(book.results(id), ["contract", "epoch", "index", "outputs"]);
    check(graphId(id) && raw.contract === id && time(raw.epoch) && time(raw.index) && Array.isArray(raw.outputs) &&
      raw.outputs.length > 0 && raw.outputs.length <= 64);
    const result = freeze({ ...raw, outputs: freeze([...raw.outputs]) });
    check(result.outputs.every(graphId) &&
      book.view(id, account).epoch === result.epoch && await verifyResults?.(book, result, account) === true);
    check(same(book.results(id), result));
    const signature = await key.signRecord("contract-receipt", result);
    check(same(book.results(id), result));
    key.live();
    return signature;
  }
  return freeze({ settings: prefs.settings, save: prefs.save, receipt,
    complete: (review, options = {}) => submit(review, options, true),
    manual: (review, options = {}) => submit(review, options, false) });
}
