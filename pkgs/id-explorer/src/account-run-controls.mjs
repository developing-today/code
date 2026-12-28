// #32553, #32474. Only the account host supplies a ceiling. A publisher,
// submitted manifest or guest cannot choose a budget or a policy head.
import { executionBudget } from "../player/isolation/sandbox.mjs";
import { graphRecord } from "./namespace-registry.mjs";

const fields = ["bandwidthBytes", "fuel", "outputBytes", "pages", "timeMs"];
const picked = budget => Object.fromEntries(fields.map(name => [name, budget[name]]));
function check(ok) {
  if (!ok) throw Error("administration-refused");
}

export class AccountRunControls {
  #sql;
  #budget;
  #watchers = new Map();

  constructor(authority, trust) {
    this.#sql = authority.sql;
    this.#budget = id => {
      const policy = trust.runBudget(id);
      check(policy && typeof policy.source === "string");
      return executionBudget(policy);
    };
    this.#sql(`CREATE TABLE IF NOT EXISTS account_run_decisions(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, release TEXT NOT NULL,
      actor TEXT NOT NULL, nonce TEXT NOT NULL, signed TEXT NOT NULL, UNIQUE(actor,nonce))`);
    this.#sql("CREATE INDEX IF NOT EXISTS run_decisions_by_release ON account_run_decisions(release,seq)");
    for (const op of ["UPDATE", "DELETE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS preserve_run_decisions_${op}
      BEFORE ${op} ON account_run_decisions BEGIN SELECT RAISE(ABORT,'immutable run settings'); END`);
  }

  #read(id) {
    const ceiling = this.#budget(id);
    const last = this.#sql("SELECT id,signed FROM account_run_decisions WHERE release=? ORDER BY seq DESC LIMIT 1", id)[0];
    const data = last ? JSON.parse(last.signed).event.data : null;
    const limits = picked(ceiling);
    if (data) for (const name of fields) limits[name] = Math.min(data.limits[name], ceiling[name]);
    const version = graphRecord({ schema: "id.run.policy/v1", id, ceiling, prior: last?.id ?? null }).id;
    return { ceiling, version, limits, disabled: data?.disabled ?? false };
  }

  view(row) {
    const { id, kind, name, namespace } = row;
    const { version, limits, disabled, ceiling } = this.#read(id);
    const expected = graphRecord({ schema: "id.run.review/v1", release: row.expected, version }).id;
    return { id, kind, name, namespace, limits, disabled, ceiling: picked(ceiling), expected };
  }

  // Caller checks the signed envelope, active account, pinned key, clearance
  // and the distinct runtime permission inside this synchronous transaction.
  apply(row, signed, receipt) {
    const { actor, nonce, data } = signed.event;
    const { id, expected, kind, limits, disabled } = data;
    check(Object.keys(data).join() === "disabled,expected,id,kind,limits,reason" &&
      Object.keys(limits ?? {}).join() === fields.join() && typeof disabled === "boolean");
    const current = this.view(row);
    check(id === row.id && kind === row.kind && expected === current.expected);
    for (const name of fields) check(Number.isSafeInteger(limits[name]) &&
      limits[name] >= (["pages", "timeMs"].includes(name) ? 1 : 0) && limits[name] <= current.ceiling[name]);
    check(disabled !== current.disabled || fields.some(name => limits[name] !== current.limits[name]));
    this.#sql(`INSERT INTO account_run_decisions(id,release,actor,nonce,signed) VALUES(?,?,?,?,?)`,
      receipt, id, actor, nonce, JSON.stringify(signed));
    // A rollback leaves the original head active. Check after the transaction.
    queueMicrotask(() => { for (const refresh of this.#watchers.get(id) ?? []) refresh(); });
    return { id: receipt };
  }

  bind(id, hostBudget) {
    const { version, ceiling, limits } = this.#read(id);
    const host = executionBudget(hostBudget);
    const narrowed = {};
    for (const name of Object.keys(ceiling)) {
      if (typeof ceiling[name] === "number" && typeof host[name] === "number")
        narrowed[name] = Math.min(host[name], limits[name] ?? ceiling[name]);
    }
    const source = graphRecord({ schema: "id.run.effective/v1", version, host: host.source, narrowed }).id;
    const budget = executionBudget({ ...narrowed, source: "admin-" + source.slice(-64) });
    return Object.freeze({
      budget,
      current: () => {
        const now = this.#read(id);
        return !now.disabled && now.version === version;
      },
      watch: refresh => {
        let observers = this.#watchers.get(id);
        if (!observers) this.#watchers.set(id, observers = new Set());
        observers.add(refresh);
        return () => {
          observers.delete(refresh);
          if (!observers.size) this.#watchers.delete(id);
        };
      },
    });
  }
}
