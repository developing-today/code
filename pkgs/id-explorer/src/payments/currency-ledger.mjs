import { BoundedBodyError, readBoundedJson } from "../bounded-body.mjs";
import { escalate, escalations, pendingReceipt, queue } from "./receipt-queue.mjs";
import { hasBacklog, publishRecordings } from "./publish-recordings.mjs";
import { appPolicy } from "./app-policy.mjs";
import { publishCheckpoint } from "./checkpoints.mjs";
import { attest, receiptPolicy, statement, verification } from "./evidence.mjs";
import { authorityKey, commitment, sign, verifyParties } from "./signing.mjs";
import { prepareEntitlementRevocations } from "./entitlement-revocations.mjs";
import { exchangeAccess, exchangeVisible } from "./exchange.mjs";
import { registeredPolicy } from "./registered-unit.mjs";
import { admitBundle } from "./bundle-admission.mjs";
import { advanceEscrow, escrowPhases } from "./phase-gate.mjs";
import { marketAdmission } from "./market-payment.mjs";
import { provisionalAdmission } from "./provisional-gate.mjs";
import { emptyAccount, identifier, LedgerError, publicKey, requireLedger, stage } from "./stage.mjs";

const statements = [
  "CREATE TABLE IF NOT EXISTS ledger_escalation (tx_id TEXT NOT NULL, account TEXT NOT NULL, seq INTEGER NOT NULL, PRIMARY KEY(tx_id,account,seq))",
  "CREATE TABLE IF NOT EXISTS ledger_recordings (seq INTEGER PRIMARY KEY, tx_id TEXT UNIQUE NOT NULL, hash TEXT NOT NULL, target TEXT)",
  "CREATE INDEX IF NOT EXISTS ledger_unpublished ON ledger_recordings(seq) WHERE target IS NULL",
  `CREATE TRIGGER IF NOT EXISTS recording_target BEFORE UPDATE ON ledger_recordings
    WHEN OLD.target IS NOT NULL OR NEW.seq!=OLD.seq OR NEW.tx_id!=OLD.tx_id OR NEW.hash!=OLD.hash
    BEGIN SELECT RAISE(ABORT, 'immutable transfer recording'); END`,
  `CREATE TRIGGER IF NOT EXISTS recording_keep BEFORE DELETE ON ledger_recordings
    BEGIN SELECT RAISE(ABORT, 'immutable transfer recording'); END`,
  "CREATE TABLE IF NOT EXISTS ledger_state (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
  "CREATE TABLE IF NOT EXISTS ledger_log (seq INTEGER PRIMARY KEY, hash TEXT NOT NULL, event TEXT NOT NULL)",
  "CREATE TABLE IF NOT EXISTS ledger_tx (id TEXT PRIMARY KEY, data TEXT NOT NULL)",
  `CREATE UNIQUE INDEX IF NOT EXISTS ledger_purchase_id ON ledger_tx(json_extract(data,'$.ops[0].purchase_id'))
     WHERE json_extract(data,'$.status')='settled' AND json_extract(data,'$.ops[0].kind')='purchase-issuance'`,
  "CREATE TABLE IF NOT EXISTS ledger_nonce (caller TEXT, nonce TEXT, id TEXT NOT NULL, PRIMARY KEY(caller,nonce))",
  "CREATE TABLE IF NOT EXISTS ledger_submission (submission TEXT PRIMARY KEY, id TEXT NOT NULL)",
  "CREATE TABLE IF NOT EXISTS ledger_reversal (original TEXT PRIMARY KEY, compensation TEXT NOT NULL)",
  "CREATE TABLE IF NOT EXISTS ledger_evidence (tx_id TEXT, seq INTEGER, PRIMARY KEY(tx_id,seq))",
  "CREATE INDEX IF NOT EXISTS ledger_log_hash ON ledger_log(hash)",
];
const checkpointInterval = 60 * 60_000;

// Exactly one actor per registered unit. All operations, including alarms,
// share this queue because signing yields to the event loop. A submission
// stages its changes in memory, then commits every projection and signed
// journal entry in a single synchronous SQLite transaction.
export class CurrencyLedger {
  constructor(ctx, env) {
    this.ctx = ctx;
    this.env = env;
    this.storage = ctx.storage;
    this.sql = this.storage.sql;
    for (const sql of statements) this.sql.exec(sql);
    this.tail = Promise.resolve();
  }

  serial(fn) {
    const result = this.tail.then(fn);
    this.tail = result.catch(() => {});
    return result;
  }

  read(sql, ...bindings) {
    return this.sql.exec(sql, ...bindings).toArray()[0];
  }

  load(key) {
    const row = this.read("SELECT value FROM ledger_state WHERE key=?", key);
    return row ? JSON.parse(row.value) : null;
  }

  save(key, data) {
    this.sql.exec("INSERT OR REPLACE INTO ledger_state(key,value) VALUES (?,?)", key, JSON.stringify(data));
  }

  async open(unit) {
    requireLedger(identifier(unit) && this.ctx.id.toString() === this.env.LEDGER.idFromName(unit).toString(),
      "unit-mismatch");
    if (this.unit === unit) return;
    const units = this.env.LEDGER_UNITS;
    if (!units || !Object.hasOwn(units, unit)) throw Error("Unregistered currency");
    const policy = registeredPolicy(this.env, unit);
    if (!publicKey(policy?.issuer) || !publicKey(policy?.operator) || !publicKey(policy?.authority))
      throw Error("Missing currency policy");
    this.secret = await authorityKey(this.env.LEDGER_SIGNER, policy.authority);
    this.policy = policy;
    if (!this.load("unit")) {
      this.storage.transactionSync(() => {
        this.save("unit", unit);
        if (policy.currency_id) this.save("currency_id", policy.currency_id);
        for (const id of ["issuance", "fees", "revoked", "escrow"]) this.save("account:" + id, emptyAccount(id));
      });
    }
    requireLedger(this.load("unit") === unit, "unit-mismatch");
    requireLedger((this.load("currency_id") ?? undefined) === policy.currency_id, "currency-changed");
    // An upgraded unit can have a checkpoint and no remaining alarm.
    if (hasBacklog(this) && await this.storage.getAlarm() === null)
      await this.storage.setAlarm(Date.now() + 1000);
    this.unit = unit;
  }

  // Only the *posting address* is stable. Never substitute it into a
  // signature check. Binding history fixes the first controller key as
  // the identifier of this app's treasury, including after revocation.
  postingAccount(id) {
    const registry = this.env.APP_BINDINGS;
    if (!publicKey(id) || !registry) return id;
    const key = registry.byKey(id);
    if (!key || key.version === 1) return id;
    const root = registry.history(key.app, 0, 1)[0];
    requireLedger(root?.action === "bind" && root.version === 1 && root.app === key.app &&
      publicKey(root.key) && !this.load("account:" + id), "app-account-conflict");
    return root.key;
  }

  account(id) {
    const initial = emptyAccount(id);
    const row = this.load("account:" + this.postingAccount(id));
    return row ? { ...row, id } : initial;
  }

  // The immutable proposal and transaction retain the actual signer.
  // Only the storage view, holds, instruments and signed balance deltas
  // use the treasury address. Reversals compare the same historical view.
  stagePayments(ops, at, fees, txId) {
    if (!this.env.APP_BINDINGS) return stage(ops, this, at, fees, txId);
    const addresses = new Map();
    const resolve = key => {
      if (!addresses.has(key)) addresses.set(key, this.postingAccount(key));
      return addresses.get(key);
    };
    const project = op => ({ ...op, from: resolve(op.from),
      ...(op.to !== undefined && { to: resolve(op.to) }),
      ...(op.custodian !== undefined && { custodian: resolve(op.custodian) }) });
    const view = {
      account: id => this.account(id), hold: id => this.hold(id),
      transaction: id => {
        const tx = this.transaction(id);
        return tx && { ...tx, ops: tx.ops.map(project) };
      },
    };
    const staged = stage(ops.map(project), view, at, fees, txId);
    staged.addressesCurrent = () => {
      try {
        for (const [key, account] of addresses) if (account !== this.postingAccount(key)) return false;
        return true;
      } catch { return false; }
    };
    return staged;
  }

  hold(id) {
    requireLedger(identifier(id), "bad-hold-id");
    return this.load("hold:" + id);
  }

  transaction(id) {
    const row = this.read("SELECT data FROM ledger_tx WHERE id=?", id);
    if (!row) return null;
    const tx = JSON.parse(row.data);
    const link = this.read("SELECT compensation FROM ledger_reversal WHERE original=?", id);
    return link ? { ...tx, reversed_by: link.compensation } : tx;
  }

  tip() {
    return this.read("SELECT seq AS count,hash AS tip FROM ledger_log ORDER BY seq DESC LIMIT 1") ??
      { count: 0, tip: null };
  }

  async record(domain, data) {
    const record = { ...data, unit: this.unit, authority: this.policy.authority };
    return { record, signature: await sign(this.secret, domain, record) };
  }

  async schedule(at) {
    if (await this.storage.getAlarm() === null) await this.storage.setAlarm(at + checkpointInterval);
  }

  // Both signed intents and contract executions use the same immutable
  // journal. Preparing signatures must never advance the ledger tip.
  async prepareJournal(tx, result, requestId, staged) {
    const { tx_id, submission_id, intent_hash: intentHash, status, at, reason, ops } = tx;
    const journal = [];
    let { count, tip } = this.tip();
    const append = async (state, id, detail) => {
      const entry = await this.record("event", { seq: ++count, previous: tip, at, tx_id: id, state, detail });
      tip = commitment("entry", entry);
      journal.push({ ...entry, hash: tip });
    };
    await append("proposed", tx_id, { submission_id, intent_hash: intentHash, proposal_hash: requestId });
    if (staged) await append("authorized", tx_id, { actors: ops.map(op => op.actor) });
    await append(status, tx_id, { result_hash: commitment("result", result), reason: reason ?? null });
    if (staged) {
      for (const id of staged.reversed) await append("reversed", id, { compensation: tx_id });
    }

    return journal;
  }

  writeJournal({ intent, proposal, tx, journal, authenticated }) {
    const { caller, idempotency_key: nonce, submission_id } = intent;
    const { tx_id } = tx;
    if (authenticated) {
      this.sql.exec("INSERT INTO ledger_nonce VALUES (?,?,?)", caller, nonce, tx_id);
      this.sql.exec("INSERT INTO ledger_submission VALUES (?,?)", submission_id, tx_id);
    }
    this.save("proposal:" + tx_id, proposal);
    this.sql.exec("INSERT INTO ledger_tx VALUES (?,?)", tx_id, JSON.stringify(tx));
    for (const event of journal)
      this.sql.exec("INSERT INTO ledger_log VALUES (?,?,?)", event.record.seq, event.hash, JSON.stringify(event));
  }

  async submit(proposal, invalidated = false, ticket = null) {
    const intent = proposal?.intent;
    requireLedger(intent?.unit === this.unit && publicKey(intent.caller) &&
      identifier(intent.idempotency_key) && identifier(intent.submission_id) &&
      Array.isArray(intent.ops) && intent.ops.length > 0 && intent.ops.length <= 64, "bad-intent");
    const { caller, idempotency_key: nonce, submission_id } = intent;
    // A contract has its own signature domain. An ordinary submission
    // must never claim an execution slot, including via the retry path.
    const reserved = /^(ctr|cyc)-[0-9a-f]{64}$/;
    requireLedger(!reserved.test(nonce) && !reserved.test(submission_id), "reserved-contract-submission");
    const intentHash = commitment("intent", intent);
    const transactionId = commitment("transaction", { unit: this.unit, caller, nonce, intentHash });
    const requestId = commitment("proposal", proposal);
    const retry = this.read("SELECT id FROM ledger_nonce WHERE caller=? AND nonce=?", caller, nonce);
    const original = retry && this.transaction(retry.id);
    if (original?.intent_hash === intentHash &&
      commitment("proposal", this.load("proposal:" + retry.id)) === requestId) return original;
    // Invalid proofs get their own durable failure without allowing a
    // stranger to consume a signer's idempotency key.
    const failed = this.transaction(requestId);
    // Missing phase evidence is recorded once. A later signature can
    // authorize this exact same proposal without reserving it prematurely.
    if (failed && !ticket && failed.reason !== "missing-phase-confirmation") return failed;
    const at = Date.now();
    let authenticated = false, phases, reason, staged, admission, permitted, market, bundle;
    const spent = new Map();
    try {
      requireLedger(!invalidated, invalidated || "app-binding-changed");
      exchangeAccess(this, intent, ticket);
      admission = appPolicy(this.env, this.unit, { proposal }, at);
      requireLedger(admission.policy.authority === this.policy.authority, "authority-changed");
      requireLedger(admission.policy.currency_id === this.policy.currency_id, "currency-changed");
      // Submission IDs are unit-wide. A signed ordinary transfer must not
      // consume a predictable hosted checkout ID before its confirmation.
      if (admission.policy.provisional_policy && /^(purchase|reverse)-[0-9a-f]{64}$/.test(submission_id))
        requireLedger(caller === admission.policy.operator && nonce === submission_id &&
          intent.ops.every(op => op?.kind === (submission_id.startsWith("purchase-")
            ? "purchase-issuance" : "revocation")), "reserved-purchase-submission");
      market = marketAdmission(this, intent, admission.policy);
      bundle = await admitBundle(this, proposal, admission.policy);
      // Bundles have their own stricter direct-party signature format.
      // No delegated grant may be consumed by that admission path.
      const usage = bundle ? new Map() : await verifyParties(proposal, admission.policy, at);
      if (original?.intent_hash === intentHash) return original;
      requireLedger(!retry, "idempotency-conflict");
      requireLedger(!this.read("SELECT 1 FROM ledger_submission WHERE submission=?", submission_id),
        "submission-conflict");
      authenticated = true;
      requireLedger(at < intent.valid_until, "expired");
      for (const [id, { amount, cap, rateWindowMs }] of usage) {
        const previous = this.load("spent:" + id);
        if (rateWindowMs !== undefined) {
          // One durable row per signed condition. Only a later authority
          // time window resets it. Never trust a client or proposal clock.
          const period = Number(BigInt(at) / BigInt(rateWindowMs));
          if (previous !== null) requireLedger(Number.isSafeInteger(previous.period) &&
            previous.period >= 0 && previous.period <= period && Number.isSafeInteger(previous.count) &&
            previous.count > 0 && BigInt(previous.count) <= cap, "charge-rate-limit");
          const used = previous?.period === period ? BigInt(previous.count) : 0n;
          requireLedger(used + amount <= cap, "charge-rate-limit");
          spent.set(id, { period, count: Number(used + amount) });
          continue;
        }
        const n = BigInt(previous ?? 0) + amount;
        requireLedger(n <= cap, "cumulative-cap");
        spent.set(id, String(n));
      }
      permitted = provisionalAdmission(this, admission.policy, intent, ticket, market);
      const candidate = bundle ? bundle.stage(at, transactionId) :
        this.stagePayments(intent.ops, ticket?.at ?? at, market?.record.fees ?? admission.policy.fees, transactionId);
      if (!ticket && !market) phases = await escrowPhases(this, intent, at);
      staged = candidate;
    } catch (error) {
      // A coordinator decision is already final. A transient freeze or
      // outage must pause its delivery, never consume its terminal nonce.
      if (ticket?.at !== undefined || !(error instanceof LedgerError)) throw error;
      reason = error.message;
      if (reason === "missing-phase-confirmation") authenticated = false;
    }

    if (failed && !authenticated) return failed;
    const tx_id = authenticated ? transactionId : requestId;
    const status = staged ? "settled" : "failed";
    const outputs = staged?.outputs ?? [];
    const receipt = staged && receiptPolicy(intent.ops, at, admission.policy);
    if (phases?.some(p => staged.holds.get(p.hold_id)?.state === "open")) receipt.class = "B";
    const result = await this.record("outputs", { tx_id, submission_id, intent_hash: intentHash, at,
      status, reason: reason ?? null, outputs,
      ...(staged && permitted.plan?.reversal_at !== undefined && { reversal_at: permitted.plan.reversal_at }),
      ...(staged && bundle && { bundle: bundle.record }),
      ...(staged && market && { market: market.record }),
      ...(staged && market?.escrow && { escrow: market.escrow }),
      ...(staged && admission.policy.currency_id && { currency_id: admission.policy.currency_id,
        registry_head: admission.policy.registry_head }),
      ...(staged && admission.policy.bindings && { proposal_hash: requestId }),
      ...(staged && admission.bindings.length && { app_bindings: admission.bindings }),
      ...(staged && { receipt }),
      ...(phases?.length && { phases }),
      ...(staged?.instruments?.length && { instruments: staged.instruments }),
      ...(staged?.obligations?.length && { obligations: staged.obligations }) });
    const tx = { ...result.record, signature: result.signature, ops: intent.ops };
    const writeRevocations = staged && permitted.plan?.entitlements.length ?
      await prepareEntitlementRevocations(this, permitted.plan, tx, at) : null;
    const journal = await this.prepareJournal(tx, result, requestId, staged);

    // Schedule before commit. A crash here can produce an empty alarm,
    // never a committed transaction that has no checkpoint wake-up.
    await this.schedule(at);
    const committed = this.storage.transactionSync(() => {
      // Signing and scheduling yield. Pin the same active registry heads
      // inside the final write, including app proposals on direct transfers.
      if (staged && (!admission.current() || staged.addressesCurrent?.() === false)) return "app-binding-changed";
      if (staged && bundle && !bundle.current()) return "bundle-changed";
      if (staged && market && !market.current()) return "market-order-changed";
      if (staged && ticket && !ticket.current()) return "exchange-unavailable";
      if (staged && !permitted.current()) return "payment-policy-changed";
      if (staged) {
        for (const [id, row] of staged.accounts) this.save("account:" + id, row);
        for (const [id, row] of staged.holds) this.save("hold:" + id, row);
        if (!ticket && !market) advanceEscrow(this, staged, tx_id);
        for (const [id, value] of spent) this.save("spent:" + id, value);
        for (const id of staged.reversed) this.sql.exec("INSERT INTO ledger_reversal VALUES (?,?)", id, tx_id);
      }
      this.writeJournal({ intent, proposal, tx, journal, authenticated });
      if (staged && bundle) bundle.commit(tx_id);
      if (staged && market) market.commit(tx_id);
      if (staged && ticket) ticket.commit(tx_id);
      writeRevocations?.();
      return true;
    });
    // On a race, no write occurred. Keep the serial lane and record the
    // failed authorization without consuming a nonce or spending a cap.
    if (typeof committed === "string") {
      requireLedger(ticket?.at === undefined, committed);
      return this.submit(proposal, committed);
    }
    return tx;
  }

  async checkpoint() {
    exchangeVisible(this);
    const published = await this.publishTip();
    await publishRecordings(this);
    return published;
  }

  async publishTip() {
    const current = this.tip();
    if (!current.count) return null;
    let published = this.load("published");
    if (published?.record.count === current.count) return published;
    // Retry the exact bytes if publication or the subsequent local write
    // was interrupted. The graph object and binding are both idempotent.
    do {
      let pending = this.load("pending");
      if (!pending) {
        pending = await this.record("checkpoint", { ...current, at: Date.now(), operator: this.policy.operator,
          issuance: this.account("issuance").available, revoked: this.account("revoked").available,
          escrow: this.account("escrow").held, previous: published?.binding.target ?? null });
        this.save("pending", pending);
      }
      const binding = await publishCheckpoint(this.env, this.unit, pending);
      published = { ...pending, binding };
      this.storage.transactionSync(() => {
        this.save("published", published);
        this.save("pending", null);
      });
    } while (published.record.count < current.count);
    return published;
  }

  alarm() {
    return this.serial(async () => {
      try {
        await this.open(this.load("unit"));
        exchangeVisible(this);
        if (hasBacklog(this)) {
          await publishRecordings(this);
          // A short continuation alarm cannot publish another hourly
          // checkpoint just because new settlements arrived during drain.
          if (!hasBacklog(this) && this.tip().count > this.load("published").record.count)
            await this.storage.setAlarm(Date.now() + checkpointInterval);
        } else await this.checkpoint();
      } catch (error) {
        await this.storage.setAlarm(Date.now() + checkpointInterval);
        throw error;
      }
    });
  }

  async fetch(request) {
    if (request.method !== "POST") return new Response(null, { status: 405 });
    try {
      const message = await readBoundedJson(request, 128 << 10);
      requireLedger(message && typeof message === "object", "bad-request");
      const { unit, op, value } = message;
      const result = await this.serial(async () => {
        await this.open(unit);
        exchangeVisible(this);
        switch (op) {
          case "submit": return this.submit(value);
          case "account": return this.account(value);
          case "queue": return queue(this, value);
          case "pending-receipt": return pendingReceipt(this, value);
          case "escalate": return escalate(this, value);
          case "escalations": return escalations(this, value);
          case "statement": return statement(this, value);
          case "verify": return verification(this, value);
          case "after":
          case "contest":
          case "appeal": return attest(this, op, value);
          case "hold": return this.hold(value);
          case "transaction":
            requireLedger(typeof value === "string", "bad-transaction");
            return this.transaction(value);
          case "checkpoint": return this.checkpoint();
          case "log": {
            const { after, limit } = value ?? {};
            requireLedger(Number.isSafeInteger(after) && after >= 0 &&
              Number.isInteger(limit) && limit > 0 && limit <= 100, "bad-page");
            return this.sql.exec("SELECT event FROM ledger_log WHERE seq>? ORDER BY seq LIMIT ?", after, limit)
              .toArray().map(row => JSON.parse(row.event));
          }
          default: throw new LedgerError("unknown-operation");
        }
      });
      return Response.json(result);
    } catch (error) {
      if (error instanceof BoundedBodyError || error instanceof LedgerError)
        return new Response(null, { status: error.status ?? 400 });
      throw error;
    }
  }
}
