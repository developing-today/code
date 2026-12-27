// #32587. Import-free generation also lets the trusted corpus publisher
// reconstruct the exact submitted schedule without importing a PR's code.
// Expected balances are closed-form arithmetic on the selected race/fault.
// The adapter sees only input. No key, result, clock or fault flag is shared.
export const integratedClasses = Object.freeze(["integrated-cycle", "integrated-resume",
  "integrated-join", "integrated-revoke"]);

const [a, b, c, x, y, z] = Array.from("123456", digit => digit.repeat(64));
const graph = digit => "content/raw-blake3-256." + digit.repeat(64);
const direct = key => ({ mode: "direct", principal: key, signer: key });
const leg = (from, to, amount) => ({ from, to, actor: direct(from), amount: String(amount), contingent: "all" });
const move = (from, to, amount, unit = "u") => ({ ...leg(from, to, amount), unit, kind: "transfer", fee: "0" });
const wallets = (a, b = 0, c = 0, d = 0, e = 0, f = 0, fees = 0, issued = 0, revoked = 0) =>
  [a, b, c, d, e, f, fees, issued, revoked].map(String);
const phase = (name, unit, type, at) => [name, unit, type, type === "C" ? null : at + 50];
const arrival = (id, at, rank, data = {}) => ({ id, at, rank, ...data });

function cycle(random, n, at) {
  const reserve = n / 2n, residual = BigInt(random(3)), release = reserve - residual;
  const fault = random(5), short = fault === 1, overdraw = fault === 2, reordered = fault === 3;
  const operations = [
    move(a, b, n),
    { ...leg(b, c, reserve), kind: "hold", hold_id: "r", conditions: "proof", expires: at + 1, on_expiry: "refund" },
    { ...leg(b, c, overdraw ? reserve + 1n : release), kind: "release", hold_id: "r" },
    move(c, a, release), move(b, c, short ? reserve + 1n : reserve, "v"),
  ];
  if (reordered) [operations[2], operations[3]] = [operations[3], operations[2]];
  // All these transfers race for the same exact balance. The input is
  // deliberately in reverse delivery order. Only one can ever settle.
  const competitors = 4 + random(13), rank = random(2) ? 0 : 1 + random(competitors);
  const events = [], journal = [], phases = [];
  const wins = !rank && !short && !overdraw && !reordered;
  if (wins) phases.push(phase("ring", "u", "B", at), phase("ring", "v", "B", at));
  for (let i = 0; i <= competitors; i++) {
    const ring = i === rank, id = ring ? "ring" : "rival-" + i;
    const paid = wins ? ring : i === (rank === 0 ? 1 : 0);
    const failure = ring && !rank && overdraw ? "overdrawn-hold" : "insufficient-funds";
    events.unshift(arrival(id, at, i));
    journal.push([id, paid ? "settled" : failure]);
    if (paid && !ring) phases.push(phase(id, "u", "A", at));
  }
  return { input: { scenario: "cycle", opening: wallets(n, 0, 0, 0, reserve), operations, events,
    rival: { kind: "transfer", from: a, to: c, actor: direct(a), amount: String(n), fee: "0" } },
  expected: { balances: wins ? wallets(release, n - reserve, 0, 0, 0, reserve) : wallets(0, 0, n, 0, reserve),
    held: String(wins ? residual : 0n), phases, journal, counts: [[1, +wins, 0, +!wins]], frozen: false } };
}

function resume(random, n, at) {
  const half = n / 2n, stop = random(2) === 0, opens = at + 1_000_000_000 + random(1000);
  const template = { stages: [
    { ops: [move(a, b, n)] },
    { mode: "all-atomic", stages: [{ stages: [
      { ops: [move(b, c, half)], conditions: [{ kind: "window", start: opens, end: opens + 8 }] },
      { ops: [move(c, a, half + 1n)], conditions: [{ kind: "total", unit: "u", max: String(n + 2n * half + 1n) }] },
    ] }] },
  ] };
  const token = { through: 1, signer: x, next: "resume" };
  const events = [
    arrival("execute", at, 0, { stop }),
    arrival("foreign", at, 1, { receipt: { ...token, signer: y } }),
    arrival("unsigned-next", at, 2, { receipt: { ...token, next: "other" } }),
    arrival("early", opens - 1, 0, { receipt: token }),
    arrival("retry", opens, 0, { receipt: token }),
    arrival("refill", opens + 1, 0, { transfer: { kind: "transfer", actor: direct(b), from: b, to: c, amount: "1" } }),
    arrival("resume", opens + 1, 1, { receipt: token }),
    arrival("repeat", opens + 2, 0, { receipt: token }),
  ];
  return { input: { scenario: "resume", opening: wallets(n), template, events, actor: x,
    denials: [{ action: "resume", when: { not: { field: "receipt", is: x } } }] },
  expected: { balances: wallets(half + 1n, n - half - 1n), held: "0", frozen: false,
    counts: [[4, 1, stop ? 1 : 2, 1]],
    phases: [phase("execute", "u", "B", at), phase("refill", "u", "A", opens + 1),
      phase("resume", "u", "B", opens + 1)],
    journal: [["execute", stop ? "stopped" : "condition"], ["foreign", "receipt"], ["unsigned-next", "receipt"],
      ["early", "condition"], ["retry", "insufficient-funds"], ["refill", "settled"], ["resume", "settled"],
      ["repeat", "exhausted"]] } };
}

function join(random, n, at) {
  const fault = random(9), expired = fault === 1, denied = fault === 2, price = fault === 3;
  const capped = fault === 4, short = fault === 5, revokedFirst = fault === 6, stale = fault === 7;
  const contract = graph("2"), peer = graph("3");
  const grants = [
    { id: "parent", issuer: x, delegate: y, start: 0, valid_until: at + 50, depth: 1, contract,
      deny: [{ action: "combine", when: { field: "contract", is: denied ? peer : graph("4") } }] },
    { id: "child", issuer: y, delegate: z, start: at - 1, valid_until: expired ? at : at + 1, depth: 0, contract },
  ];
  const rate = { id: graph("1"), at: stale ? at + 1 : at, numerator: price ? "4" : "5", denominator: "3" };
  const left = { stages: [{ ops: [move(a, b, short ? n - 1n : n)], conditions: [
    { kind: "rate", base: "u", quote: "v", numerator: "5", denominator: "3", test: "gte", source: { desk: "seller" } },
  ] }] };
  const right = { stages: [{ ops: [move(b, c, n)], conditions: [
    { kind: "total", unit: "u", from: b, max: String(capped ? n - 1n : n) },
  ] }] };
  const final = arrival("delegate", at, revokedFirst ? 3 : 2, { by: z });
  const retire = arrival("retire", at, revokedFirst ? 2 : 3, { revoke: "parent" });
  const status = expired || revokedFirst ? "delegation" : denied ? "denied" :
    price || capped || stale ? "condition" : short ? "insufficient-funds" : "settled";
  const admitted = !expired && !revokedFirst && !denied, settled = status === "settled";
  const count = [+admitted, +settled, +(status === "condition"), +short];
  const last = [["delegate", status], ["retire", "revoked"]];
  return { input: { scenario: "join", opening: wallets(n), grants, rate, left, right, peer, threshold: 2,
    events: [retire, final, arrival("repeat", at, 1, { by: a }), arrival("first", at, 0, { by: a })] },
  expected: { balances: settled ? wallets(0, 0, n) : wallets(n), held: "0", frozen: false,
    counts: [count, [...count]], phases: settled ? [phase("delegate", "u", "B", at)] : [],
    journal: [["first", "held"], ["repeat", "held"], ...(revokedFirst ? last.reverse() : last)] } };
}

function revoke(random, n, at) {
  const actor = { ...direct(x), admin_id: x, capability_id: "operator" };
  const purchase_id = graph("5"), issuance = graph("6"), freeze_id = graph("7");
  const first = random(2) === 0, amount = n / 2n;
  const issue = { kind: "purchase-issuance", from: "issuance", to: a, amount: String(n), actor: direct(x),
    purchase_id, policy_id: graph("8"), method: "steam" };
  const charge = { kind: "charge", actor: { mode: "delegated", principal: a, signer: b,
    capability_id: "shop", chain_hash: graph("2") }, from: a, to: b, amount: String(amount), fee: "1" };
  const freeze = { kind: "freeze", actor, from: b, rationale: "review" };
  const spend = { kind: "charge", actor: { mode: "delegated", principal: b, signer: c,
    capability_id: "supplier", chain_hash: graph("3") }, from: b, to: c, amount: "1", fee: "0" };
  const events = [arrival("issue", at, 0, { ops: [issue], reference: issuance }),
    arrival("charge", at, 1, { ops: [charge], fee: "1" }),
    arrival("freeze", at + 1, first ? 0 : 1, { ops: [freeze], reference: freeze_id }),
    arrival("spend", at + 1, first ? 1 : 0, { ops: [spend] })];
  const balance = [[a, n - amount], [b, amount - (first ? 1n : 2n)], ...(!first ? [[c, 1n]] : []), ["fees", 1n]];
  const ops = balance.map(([from, value]) => ({ kind: "revocation", actor, from, to: "revoked",
    amount: String(value), purchase_id, issuance, ...(from === b && { freeze_id }) }));
  const corrected = at + 86_400_000;
  events.push(arrival("wrong-link", corrected, 0, { ops: ops.map(op => op.from === b ?
    { ...op, freeze_id: graph("9") } : op) }), arrival("return", corrected, 1, { ops }));
  const race = [["freeze", "settled"], ["spend", first ? "frozen" : "settled"]];
  return { input: { scenario: "revoke", opening: wallets(0), events },
    expected: { balances: wallets(0, 0, 0, 0, 0, 0, 0, -n, n), held: "0", counts: [], frozen: true,
      phases: [phase("issue", "u", "A", at), phase("charge", "u", "A", at),
        ...(!first ? [phase("spend", "u", "A", at + 1)] : []),
        phase("freeze", "u", "C", at + 1), phase("return", "u", "C", corrected)],
      journal: [["issue", "settled"], ["charge", "settled"], ...(first ? race : race.reverse()),
        ["wrong-link", "bad-freeze-link"], ["return", "settled"]] } };
}

export function generateIntegrated(seed) {
  if (!Number.isInteger(seed) || seed < 0 || seed > 0xffffffff) throw Error("seed must be uint32");
  let state = seed;
  function random(bound) {
    state = (state + 0x9e3779b9) >>> 0;
    let bits = Math.imul(state ^ state >>> 16, 0x21f0aaad);
    bits = Math.imul(bits ^ bits >>> 15, 0x735a2d97);
    return ((bits ^ bits >>> 15) >>> 0) % bound;
  }
  const index = seed % integratedClasses.length;
  const amount = BigInt(12 + random(10_000)) + (random(4) ? 0n : 1n << 96n);
  const trace = [cycle, resume, join, revoke][index](random, amount, 2 + random(100_000));
  return { version: 1, kind: integratedClasses[index], seed, ...trace };
}
