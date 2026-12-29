// #32579. Private coordinator storage. The caller validates the signed
// execution and prepares every unit first, then calls commit() in the
// same transactionSync as the contract frontier. Acknowledgments report
// delivery of this irrevocable decision. They can never change its terms.
import { commitment } from "./signing.mjs";
import { identifier, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "invalid-cycle-decision");
const graph = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
const freeze = Object.freeze;
function read(input, key) {
  const d = Object.getOwnPropertyDescriptor(input, key);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}
function exact(input, keys) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === keys.length);
  return Object.fromEntries(keys.map(key => [key, read(input, key)]));
}

function capture(input) {
  const record = exact(input, ["id", "contract", "submission_id", "digest", "transactions"]);
  const { id, contract, submission_id, digest, transactions } = record;
  check(graph(id) && graph(contract) && graph(digest) &&
    typeof submission_id === "string" && /^cyc-[0-9a-f]{64}$/.test(submission_id));
  check(Array.isArray(transactions) && Object.getPrototypeOf(transactions) === Array.prototype &&
    transactions.length > 0 && transactions.length <= 64 && Reflect.ownKeys(transactions).length === transactions.length + 1);
  const units = new Set();
  record.transactions = freeze(Array.from({ length: transactions.length }, (_, i) => {
    const tx = exact(read(transactions, i), ["unit", "tx_id", "hash"]);
    check(identifier(tx.unit) && !units.has(tx.unit) && graph(tx.tx_id) && graph(tx.hash));
    units.add(tx.unit);
    return freeze(tx);
  }));
  return freeze(record);
}

export class CycleDecisions {
  #storage;

  constructor(storage) {
    this.#storage = storage;
    this.#sql(`CREATE TABLE IF NOT EXISTS cycle_decisions(
      id TEXT PRIMARY KEY NOT NULL, contract TEXT NOT NULL, submission TEXT UNIQUE NOT NULL,
      body TEXT NOT NULL, seal TEXT NOT NULL)`);
    this.#sql("CREATE INDEX IF NOT EXISTS cycles_by_contract ON cycle_decisions(contract)");
    this.#sql(`CREATE TABLE IF NOT EXISTS cycle_applied(
      decision TEXT NOT NULL REFERENCES cycle_decisions(id), unit TEXT NOT NULL, hash TEXT NOT NULL,
      PRIMARY KEY(decision,unit))`);
    this.#sql(`CREATE TABLE IF NOT EXISTS cycle_members(
      contract TEXT NOT NULL, decision TEXT NOT NULL REFERENCES cycle_decisions(id),
      PRIMARY KEY(contract,decision))`);
    for (const table of ["cycle_decisions", "cycle_applied", "cycle_members"]) {
      for (const action of ["UPDATE", "DELETE"])
        this.#sql(`CREATE TRIGGER IF NOT EXISTS retain_${table}_${action}
          BEFORE ${action} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable cycle'); END`);
    }
    // SQLite REPLACE can bypass DELETE triggers if recursive triggers
    // are disabled. Bar any incoming row that would displace a prior one.
    this.#sql(`CREATE TRIGGER IF NOT EXISTS retain_cycle_decisions_insert BEFORE INSERT ON cycle_decisions
      WHEN EXISTS(SELECT 1 FROM cycle_decisions WHERE id=NEW.id OR submission=NEW.submission)
      BEGIN SELECT RAISE(ABORT,'duplicate cycle'); END`);
    this.#sql(`CREATE TRIGGER IF NOT EXISTS retain_cycle_applied_insert BEFORE INSERT ON cycle_applied
      WHEN EXISTS(SELECT 1 FROM cycle_applied WHERE decision=NEW.decision AND unit=NEW.unit)
      OR NOT EXISTS(SELECT 1 FROM cycle_decisions d, json_each(d.body,'$.transactions') tx
        WHERE d.id=NEW.decision AND json_extract(tx.value,'$.unit')=NEW.unit
          AND json_extract(tx.value,'$.hash')=NEW.hash)
      BEGIN SELECT RAISE(ABORT,'invalid cycle acknowledgment'); END`);
  }

  #sql(query, ...args) { return this.#storage.sql.exec(query, ...args).toArray(); }

  commit(input, members = []) {
    const record = capture(input);
    const existing = this.decision(record.id);
    const body = JSON.stringify(record);
    if (existing) check(JSON.stringify(existing) === body);
    else this.#sql("INSERT INTO cycle_decisions VALUES(?,?,?,?,?)",
      record.id, record.contract, record.submission_id, body, commitment("cycle-decision", record));
    for (const contract of members) {
      check(graph(contract));
      this.#sql("INSERT OR IGNORE INTO cycle_members VALUES(?,?)", contract, record.id);
    }
    return true;
  }

  decision(id) {
    check(graph(id));
    const row = this.#sql("SELECT * FROM cycle_decisions WHERE id=?", id)[0];
    if (!row) return null;
    const saved = capture(JSON.parse(row.body));
    check(saved.id === id && row.contract === saved.contract && row.submission === saved.submission_id &&
      row.seal === commitment("cycle-decision", saved));
    return saved;
  }

  #applied(record) {
    const receipts = this.#sql("SELECT unit,hash FROM cycle_applied WHERE decision=?", record.id);
    const applied = new Set();
    for (const { unit, hash } of receipts) {
      check(record.transactions.some(tx => tx.unit === unit && tx.hash === hash));
      applied.add(unit);
    }
    return applied;
  }

  acknowledge(id, unit, hash) {
    const record = this.decision(id);
    check(record && record.transactions.some(tx => tx.unit === unit && tx.hash === hash));
    if (!this.#applied(record).has(unit)) this.#sql("INSERT INTO cycle_applied VALUES(?,?,?)", id, unit, hash);
    return true;
  }

  applied(id, unit) {
    check(identifier(unit));
    const record = this.decision(id);
    return record !== null && this.#applied(record).has(unit);
  }

  complete(id) {
    const record = this.decision(id);
    return record !== null && this.#applied(record).size === record.transactions.length;
  }

  pending(contract) {
    check(graph(contract));
    const ids = this.#sql(`SELECT d.id FROM cycle_decisions d
      WHERE (contract=? OR d.id IN (SELECT decision FROM cycle_members WHERE contract=?)) AND
      (SELECT COUNT(*) FROM cycle_applied a WHERE a.decision=d.id)<>json_array_length(d.body,'$.transactions')
      ORDER BY d.rowid`, contract, contract);
    return freeze(ids.map(({ id }) => {
      const record = this.decision(id);
      check(this.#applied(record).size < record.transactions.length);
      return record;
    }));
  }
}
