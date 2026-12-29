// A trusted Explorer session supplies actor and query. The UI can save
// only its last host decision. A receipt never authorizes distribution.
import { graphRecord, stableId, verifyActionReceipt } from "./namespace-registry.mjs";
import { activeAccount, initializeControl } from "./namespace-state.mjs";

const id = value => typeof value === "string" && stableId.test(value);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const address = record => graphRecord({ schema: "id.fork.selection-ledger/v1", record }).id;

function check(ok) {
  if (!ok) throw Error("Fork selection unavailable");
}

function initialize(sql) {
  initializeControl(sql);
  sql(`CREATE TABLE IF NOT EXISTS fork_selections(
    seq INTEGER PRIMARY KEY, ledger TEXT UNIQUE NOT NULL, actor TEXT NOT NULL,
    parent TEXT NOT NULL, record TEXT NOT NULL)`);
  sql("CREATE INDEX IF NOT EXISTS fork_owner ON fork_selections(actor,parent,seq)");
  sql(`CREATE INDEX IF NOT EXISTS fork_owner_rule ON fork_selections(
    actor,parent,json_extract(record,'$.event.decision.rule'),seq)`);
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS keep_fork_selections_${op}
    BEFORE ${op} ON fork_selections BEGIN SELECT RAISE(ABORT,'immutable fork selection'); END`);
}

export function forkSelection(authority, forks, trust, actor, request) {
  const { sql, atomic } = authority, query = structuredClone(request);
  initialize(sql);
  let offered = null, seq = 0;
  const home = () => sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
  const live = () => {
    check(activeAccount(sql, actor) && trust.active(actor) === true);
  };
  const canRead = (parent, target) => {
    live();
    return trust.canRead(parent, actor) === true && trust.canRead(target, actor) === true;
  };
  async function resolve(parent, input) {
    live();
    const ticket = ++seq, options = structuredClone(input);
    offered = null;
    check(id(parent) && (id(options.pin) || (query && same(options.query, query))));
    const result = await forks.resolve(parent, actor, options);
    if (!result) return null;
    const { target, rule, trace, revision } = result;
    check(ticket === seq && canRead(parent, target) && target !== parent);
    offered = structuredClone({ decision: { parent, target, rule, trace }, revision: revision.id, options, ticket });
    return result;
  }

  async function verify(ledger, record) {
    const { event, receipt } = record;
    const { parent, target, rule, trace } = event.decision;
    const issuer = home(), stamp = receipt.event;
    check(id(ledger) && address(record) === ledger && event.schema === "id.fork.selection/v1" &&
      event.actor === actor && id(event.revision) && id(parent) && id(target) && target !== parent &&
      trace.target === target && (rule === "pin-exact" ? trace.revision === event.revision :
        rule === "float-ranked" && id(trace.policy) && id(trace.weights) && id(trace.winner)) &&
      stamp.chain === event.revision && stamp.action === graphRecord(event).id &&
      stamp.timestamp === event.at && stamp.classification === "private" && stamp.member === null &&
      await verifyActionReceipt(receipt, issuer) && issuer === home());
  }

  async function remember(input, guard = null) {
    const snapshot = offered;
    offered = null;
    check(snapshot && same(snapshot.decision, input));
    const { decision, options, revision, ticket } = snapshot, { parent, target, trace } = decision;
    const key = trust.key(actor);
    check(canRead(parent, target));
    const at = Date.now(), event = { schema: "id.fork.selection/v1", actor, decision, options, revision,
      nonce: crypto.randomUUID(), at };
    const receipt = await authority.attestAction(graphRecord(event).id, revision, null, "private", key, at);
    const record = { event, receipt }, ledger = address(record);
    await verify(ledger, record);
    // A live rank may have a new timestamp. It must still name exactly
    // the same child, revision, policy, weights and winning binding.
    const current = await forks.resolve(parent, actor, options);
    return atomic(() => {
      check(seq === ticket && current?.target === target && current.revision.id === revision &&
        current.rule === decision.rule && ["policy", "weights", "winner", "via", "mode"].every(k =>
          trace[k] === current.trace[k]) && trust.key(actor) === key && home() === receipt.event.home &&
        Date.now() >= at && canRead(parent, target));
      guard?.();
      sql("INSERT INTO fork_selections(ledger,actor,parent,record) VALUES(?,?,?,?)",
        ledger, actor, parent, JSON.stringify(record));
      return ledger;
    });
  }

  async function read(row, includeRevision = false) {
    check(row);
    const { ledger, parent } = row, record = JSON.parse(row.record);
    await verify(ledger, record);
    const { decision, revision } = record.event;
    check(parent === decision.parent);
    if (!canRead(parent, decision.target)) return null;
    // No current name, policy ranking, substitution or network fetch is
    // required. Verify the signed edge and exact held revision instead.
    const answer = await forks.resolve(parent, actor, { pin: decision.target });
    if (!answer || !canRead(parent, decision.target)) return null;
    check(answer.revision.id === revision && answer.target === decision.target);
    return includeRevision ? { ...decision, ledger, revision } : { ...decision, ledger };
  }

  async function replay(ledger) {
    live();
    check(id(ledger));
    return read(sql("SELECT * FROM fork_selections WHERE actor=? AND ledger=?", actor, ledger)[0]);
  }

  // The browser can replay an older receipt from the selected parent,
  // including one outside the recent history. Never return a decision
  // made by another actor or for a different branch to the panel.
  async function replayChoice(parent, ledger) {
    live();
    check(id(parent) && id(ledger));
    return read(sql("SELECT * FROM fork_selections WHERE actor=? AND parent=? AND ledger=?",
      actor, parent, ledger)[0], true);
  }

  async function choices(parent) {
    live();
    check(id(parent));
    const result = [];
    for (const row of sql("SELECT * FROM fork_selections WHERE actor=? AND parent=? ORDER BY seq DESC LIMIT 32",
      actor, parent).reverse()) {
      const item = await read(row);
      if (item) result.push(item);
    }
    live();
    return result.filter(item => canRead(parent, item.target));
  }

  // Select heads before checking visibility. A withdrawn head never
  // promotes an older receipt, even when that receipt is still readable.
  async function currentChoices(parent) {
    live();
    check(id(parent));
    const latest = (rule, limit) => sql(`SELECT * FROM fork_selections WHERE actor=? AND parent=?
      AND json_extract(record,'$.event.decision.rule')=? ORDER BY seq DESC LIMIT ?`, actor, parent, rule, limit);
    const [fixed] = latest("pin-exact", 1);
    const [winner, prior] = latest("float-ranked", 2);
    const pin = fixed && await read(fixed);
    const ranked = winner && await read(winner);
    const previous = ranked && prior && await read(prior);
    live();
    // Another session may have saved a new choice during verification.
    const [last] = sql("SELECT seq FROM fork_selections WHERE actor=? AND parent=? ORDER BY seq DESC LIMIT 1",
      actor, parent);
    check(!last || last.seq === fixed?.seq || last.seq === winner?.seq);
    const visible = item => item && canRead(parent, item.target) ? item : null;
    const current = visible(ranked);
    return { pin: visible(pin), ranked: current, previous: current && visible(previous) };
  }

  return { query: structuredClone(query), resolve, remember, choices, currentChoices, replay, replayChoice };
}
