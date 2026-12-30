// #32587 generation oracle. Construct the expected balances and outcomes
// algebraically from the selected fault, independently of the executor.
function movement(from, to, amount, unit = "base", kind = "transfer") {
  return { from, to, amount: String(amount), unit, kind };
}

const event = (id, order, by, data = {}) => ({ id, order, by, at: 0, rank: 0, intent: true, ...data });
const count = (attempts, successes, condition = 0, leg = 0) => ({ attempts, successes, condition, leg });

function stages(random, amount, mode) {
  // A pays B, who can only fund C with that payment. The last transfer
  // overdraws by one in the faulty variant. None of that step may leak.
  const fault = random(2) === 1;
  const sent = amount / 2n;
  const order = {
    mode, executors: ["a"],
    stages: [
      { legs: [movement("a", "b", amount)] },
      { legs: [movement("b", "c", sent), movement("c", "a", sent + BigInt(fault))] },
    ],
  };
  const committed = !fault || mode === "stage-atomic";
  const remaining = fault ? amount : amount - sent;
  return {
    input: {
      balances: { "base:a": String(amount), "base:b": "0", "base:c": "0" },
      orders: { trade: order }, events: [event("submit", "trade", "a")],
    },
    expected: {
      balances: {
        "base:a": String(committed ? amount - remaining : amount),
        "base:b": String(committed ? remaining : 0), "base:c": "0",
      },
      counts: { trade: fault ? count(1, 0, 0, 1) : count(1, 1) },
      journal: [["submit", fault ? "leg@1" : "settled"]],
    },
  };
}

function resume(random, amount) {
  const stop = random(2) === 1, opens = 1_000_000_000 + random(5_000_000);
  const order = {
    executors: ["a", "b"],
    max: { attempts: 3, condition: 3 },
    stages: [
      { legs: [movement("a", "b", amount)] },
      { opens, legs: [movement("b", "c", amount)] },
    ],
  };
  const resume = { resume: true, receipt: { by: "b", through: 1 } };
  return {
    input: {
      balances: { "base:a": String(amount), "base:b": "0", "base:c": "0" },
      orders: { trade: order },
      events: [
        event("execute", "trade", "a", stop ? { stopBefore: 1 } : {}),
        event("wrong-party", "trade", "a", { at: 1, ...resume }),
        event("early", "trade", "b", { at: opens - 1, ...resume }),
        event("resume", "trade", "b", { at: opens, ...resume }),
        event("again", "trade", "b", { at: opens + 1 }),
      ],
    },
    expected: {
      balances: { "base:a": "0", "base:b": "0", "base:c": String(amount) },
      counts: { trade: count(3, 1, stop ? 1 : 2) },
      journal: [["execute", stop ? "stopped@1" : "condition@1"], ["wrong-party", "receipt"],
        ["early", "condition@1"], ["resume", "settled"], ["again", "exhausted"]],
    },
  };
}

function quorum(random, amount) {
  const fault = ["none", "deny-combine", "revoked", "widened", "intent"][random(5)];
  const order = {
    executors: ["a", "app"], quorum: 2, combined: true, denyCombine: fault === "deny-combine",
    root: "a", chain: [
      { from: "a", to: "desk", cap: String(amount), revoked: fault === "revoked" },
      { from: "desk", to: "app", cap: String(amount + BigInt(fault === "widened")) },
    ],
    stages: [{ legs: [movement("a", "b", amount)] }],
  };
  const settled = fault === "none";
  const refusal = fault === "intent" ? "intent" : fault === "deny-combine" ? "deny-combine" : "delegation";
  const repeated = fault === "deny-combine" ? "deny-combine" : "held";
  return {
    input: {
      balances: { "base:a": String(amount), "base:b": "0" }, orders: { joint: order },
      events: [
        event("first", "joint", "a"), event("duplicate", "joint", "a", { rank: 1 }),
        event("final", "joint", "app", { rank: 2, intent: fault !== "intent" }),
      ],
    },
    expected: {
      balances: { "base:a": String(settled ? 0 : amount), "base:b": String(settled ? amount : 0) },
      counts: { joint: settled ? count(1, 1) : count(0, 0) },
      journal: [["first", repeated], ["duplicate", repeated], ["final", settled ? "settled" : refusal]],
    },
  };
}

function policy(random, amount) {
  const purchase = amount / 2n;
  // The buyer's true-currency balance is outside the reach of the reversal.
  const real = String(random(1000));
  const orders = {
    gift: { executors: ["a"], stages: [{ legs: [movement("a", "b", amount, "pending")] }] },
    gear: { executors: ["a"], stages: [{ legs: [movement("a", "b", purchase, "pending", "charge")] }] },
    revoke: { executors: ["operator"], stages: [{ legs: [
      movement("a", "revoked", amount - purchase, "pending", "revocation"),
      movement("b", "revoked", purchase, "pending", "revocation"),
    ] }] },
  };
  const row = {
    input: {
      balances: { "base:a": real, "pending:a": String(amount), "pending:b": "0", "pending:revoked": "0" },
      registry: { pending: { transferable: false } },
      orders,
      events: [event("gift", "gift", "a"), event("gear", "gear", "a", { at: 1 }),
        event("reverse", "revoke", "operator", { at: 2 })],
    },
    expected: {
      balances: { "base:a": real, "pending:a": "0", "pending:b": "0", "pending:revoked": String(amount) },
      counts: { gift: count(1, 0, 1), gear: count(1, 1), revoke: count(1, 1) },
      journal: [["gift", "condition@0"], ["gear", "settled"], ["reverse", "settled"]],
    },
  };
  // Independent platform accounts exercise an ordinary sale. A reversal
  // can return the price, find it spent, or encounter a frozen recipient.
  // Provisional clawback above never reaches any of these balances.
  const fate = ["returned", "spent", "frozen"][random(3)];
  const left = amount - purchase;
  Object.assign(row.input.balances, {
    "base:buyer": String(amount), "base:shop": "0", "base:other": "0", "base:revoked": "0",
  });
  Object.assign(row.expected.balances, {
    "base:buyer": String(fate === "returned" ? purchase : 0),
    "base:shop": String(fate === "frozen" ? purchase : 0),
    "base:other": String(fate === "spent" ? purchase : 0), "base:revoked": String(left),
  });
  row.expected.frozen = { "base:shop": "block" };
  row.expected.reversed = { "base:sale": "undo" };
  if (fate !== "returned") row.expected.obligations = [{ from: "base:shop", to: "base:buyer",
    amount: String(purchase), reversal_of: "base:sale", reason: "unreachable" }];

  function submit(id, by, leg, result = "settled", record = false) {
    orders[id] = { executors: [by], stages: [{ legs: [leg], ...(record && { record: id }) }] };
    row.input.events.push(event(id, id, by, { at: row.input.events.length }));
    row.expected.counts[id] = result === "settled" ? count(1, 1) : count(1, 0, 0, 1);
    row.expected.journal.push([id, result]);
  }
  const undo = { ...movement("shop", "buyer", purchase, "base", "reversal"), reversal_of: "sale" };
  const drain = movement("shop", "revoked", left, "base", "revocation");
  submit("sale", "buyer", movement("buyer", "shop", purchase), "settled", true);
  if (fate === "spent") submit("spent", "shop", movement("shop", "other", purchase));
  if (fate !== "frozen") submit("undo", "operator", undo);
  submit("block", "operator", { kind: "freeze", unit: "base", from: "shop" }, "settled", true);
  submit("credit", "buyer", movement("buyer", "shop", left));
  submit("debit", "shop", movement("shop", "buyer", 1n), "frozen@0");
  submit("stale", "operator", { ...drain, freeze_id: "sale" }, "bad-freeze-link@0");
  submit("drain", "operator", { ...drain, freeze_id: "block" });
  if (fate === "frozen") submit("undo", "operator", undo);
  submit("duplicate", "operator", undo, "bad-reversal@0");
  return row;
}

function race(random, amount) {
  // Submit in ID order, assign delivery tickets in an independently shuffled
  // order. Exactly the first K tickets win, regardless of submission order.
  const n = 8 + random(25), slots = 1 + random(n - 1);
  const arrival = Array.from({ length: n }, (_, i) => "p" + i);
  for (let i = n - 1; i > 0; --i) {
    const j = random(i + 1);
    [arrival[i], arrival[j]] = [arrival[j], arrival[i]];
  }
  const orders = {}, events = [], balances = { "base:a": String(amount * BigInt(slots)) };
  const result = { "base:a": "0" }, counts = {};
  for (let i = 0; i < n; i++) {
    const id = "p" + i, rank = arrival.indexOf(id), wins = rank < slots;
    orders[id] = { executors: ["a"], stages: [{ legs: [movement("a", id, amount)] }] };
    events.push(event(id, id, "a", { rank }));
    balances["base:" + id] = "0";
    result["base:" + id] = wins ? String(amount) : "0";
    counts[id] = wins ? count(1, 1) : count(1, 0, 0, 1);
  }
  return {
    input: { balances, orders, events },
    expected: { balances: result, counts, journal: arrival.map((id, i) => [id, i < slots ? "settled" : "leg@0"]) },
  };
}

const generators = { "all-atomic": stages, "stage-atomic": stages, resume, quorum, policy, race };
export const classes = Object.keys(generators);

export function generate(seed) {
  if (!Number.isInteger(seed) || seed < 0 || seed > 0xffffffff) throw Error("invalid uint32 seed");
  const kind = classes[seed % classes.length];
  let state = seed;
  // Mulberry32. A seed identifies one schedule independently of run length.
  function random(limit) {
    let t = state = (state + 0x6d2b79f5) | 0;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return Math.floor(((t ^ (t >>> 14)) >>> 0) * limit / 2 ** 32);
  }
  const amount = BigInt(2 + random(100_000)) + (random(2) ? 2n ** 53n : 0n);
  return { version: 1, kind, seed, ...generators[kind](random, amount, kind) };
}
