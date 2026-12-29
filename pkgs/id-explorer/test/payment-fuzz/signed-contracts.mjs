// #32971. Drive the production journal and ledger hosts with freshly
// signed orders. The harness supplies commands, never outcomes or counters.
import { ledgerContracts } from "../../src/payments/contract-host.mjs";
import { contractTerms } from "../../src/payments/contract-terms.mjs";
import { cycleContracts } from "../../src/payments/cycle-host.mjs";
import { sign } from "../../src/payments/signing.mjs";
import { catalogDb } from "../catalog-db.mjs";
import { proposal, signer } from "../payments/conformance.mjs";

const direct = ({ id }) => ({ mode: "direct", signer: id, principal: id });
const move = (from, to, amount) => ({ kind: "transfer", actor: direct(from),
  from: from.id, to: to.id, amount, fee: "0", contingent: "all" });
const counts = ({ counters: c }) => [c.attempts, c.successes, c.conditionFailures, c.legFailures];

export async function contracts(t, input, { buyer: a, owner, currency, env, actors }, reopen) {
  const [b, c, x, y, z] = await Promise.all(Array.from({ length: 5 }, signer));
  const unit = currency.unit, coordinator = catalogDb();
  t.after(() => coordinator.close());
  const joined = input.scenario !== "resume";
  let host, nonce = 0;
  async function restart() {
    if (host) await reopen(unit);
    const ledger = actors.get(unit);
    host = joined ? cycleContracts(coordinator, { ledger: name => actors.get(name) }) : ledgerContracts(ledger);
    if (joined) env.CYCLE = host.decisions;
  }
  await restart();
  async function fund(party, amount) {
    const op = { kind: "issuance", actor: direct(owner), from: "issuance", to: party.id, amount };
    const tx = await currency.submit(await proposal(unit, "fund-" + ++nonce, [op], [owner]));
    if (tx.status !== "settled") throw Error("fixture issuance failed");
  }
  await fund(a, input.amount);
  async function create(ops, executors, extra = {}) {
    const record = contractTerms({ creator: a.id, unit, nonce: "terms-" + ++nonce,
      template: { stages: ops.map(op => ({ ops: [op] })) },
      executors: executors.map(key => ({ principal: key.id, delegable: false })),
      threshold: executors.length, ...extra });
    const { id, parties } = await host.book.create({ record, signature: await sign(a.key, "contract-create", record) });
    for (const key of [a, b, c]) if (parties.includes(key.id)) {
      await host.book.arm(id, { signer: key.id, signature: await sign(key.key, "contract-arm", record) });
    }
    return id;
  }
  async function order(id, key, options = {}) {
    const record = host.book.command(id, { action: "execute", actor: direct(key), nonce: "order-" + ++nonce, ...options });
    return { record, signature: await sign(key.key, "contract-order", record),
      ...(record.prior ? { receipt: await sign(key.key, "contract-receipt", host.book.results(id)) } : {}) };
  }
  const journal = [], ids = [];
  const first = move(a, b, input.amount);
  if (!joined) {
    const size = String(BigInt(input.amount) + BigInt(input.delta));
    const id = await create([first, move(b, c, size)], [x], {
      limits: { attempts: 3, successes: 1, legFailures: 2, conditionFailures: 1 },
    });
    ids.push(id);
    await host.book.submit(await order(id, x));
    await restart();
    await host.recover(id);
    const prefix = host.book.history(id).filter(event => ["advanced", "failed"].includes(event.type));
    journal.push(...prefix.map(event => event.type));
    await fund(b, input.delta);
    const valid = await order(id, x, { action: "resume" });
    const foreign = await sign(y.key, "contract-receipt", host.book.results(id));
    try {
      await host.book.submit({ ...valid, receipt: foreign });
      journal.push("accepted");
    } catch (error) {
      if (error.message !== "contract-receipt") throw error;
      journal.push("receipt");
    }
    await host.book.submit(valid);
    journal.push(host.book.history(id).at(-1).type);
    await restart();
    try {
      await host.book.submit(valid);
      journal.push("accepted");
    } catch (error) {
      if (!["invalid-contract", "contract-order"].includes(error.message)) throw error;
      journal.push("replay");
    }
  } else {
    ids.push(await create([first], [x]));
    ids.push(await create([move(b, c, input.delta)], [y, z], input.deny ?
      { denials: [{ action: "combine", when: { field: "contract", is: ids[0] } }] } : {}));
    const shares = await Promise.all([[0, x], [1, y], [1, z]].map(([i, key]) => order(ids[i], key, { join: ids })));
    for (const slot of input.reverse ? [1, 0, 1] : [0, 1, 0]) await host.book.submit(shares[slot]);
    await restart();
    for (const id of ids) journal.push(host.book.head(id).held.length === 1 ? "held" : "missing");
    try { await host.book.submit(shares[2]); }
    catch (error) { if (error.message !== "contract-denied") throw error; }
    await restart();
    for (const id of ids) {
      const event = host.book.history(id).at(-1);
      journal.push(event.type === "rejected" && event.detail.reason === "contract-denied" ? "denied" : event.type);
    }
  }
  const balances = await Promise.all([a, b, c].map(async who => (await currency.account(who.id)).available));
  return { balances, counters: ids.map(id => counts(host.book.head(id))), journal };
}
