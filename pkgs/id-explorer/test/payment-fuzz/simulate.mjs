// Test-only #32524 model. The scheduler receives no expected values or seed.
// Signers represent verified identities. No grant or signature here confers
// authority outside this simulated input.
export function modelMovement(balances, legs) {
  const next = { ...balances };
  for (const { unit, from, to, amount } of legs) {
    const debit = unit + ":" + from, credit = unit + ":" + to;
    if (!/^[1-9][0-9]*$/.test(amount)) throw Error("invalid amount");
    const n = BigInt(amount);
    if (BigInt(next[debit]) < n) return null;
    next[debit] = String(BigInt(next[debit]) - n);
    next[credit] = String(BigInt(next[credit]) + n);
  }
  return next;
}

// Exercise attenuation, capability revocation, and deny-on-combine before
// counting attempts. The fixture supplies already verified grant links.
function rejection(order, event) {
  if (!event.intent) return "intent";
  if (order.combined && order.denyCombine) return "deny-combine";
  if (!order.chain || event.by === order.root) return null;
  let cap = null, signer = order.root;
  for (const link of order.chain) {
    if (link.revoked || link.from !== signer || (cap !== null && BigInt(link.cap) > cap)) {
      return "delegation";
    }
    signer = link.to;
    cap = BigInt(link.cap);
  }
  if (signer !== event.by || cap === null) return "delegation";
  const total = order.stages.flatMap(s => s.legs).reduce((sum, leg) => sum + BigInt(leg.amount), 0n);
  return total > cap ? "delegation" : null;
}

function counter() {
  return { attempts: 0, successes: 0, condition: 0, leg: 0 };
}

export function simulate({ balances, orders, events, registry }, move = modelMovement) {
  const journal = [], counts = {}, progress = new Map();
  for (const id of Object.keys(orders)) {
    counts[id] = counter();
    progress.set(id, { cursor: 0, held: new Set(), halted: false });
  }

  function execute(event) {
    const { order: id, by, at } = event;
    const order = orders[id], state = progress.get(id), c = counts[id];
    const reason = rejection(order, event);
    if (reason) return reason;
    if (!order.executors.includes(by)) return "executor";
    if (Object.entries(c).some(([key, value]) => value >= (order.max?.[key] ?? 1))) return "exhausted";
    if (state.halted) {
      if (!event.resume || event.receipt?.by !== by || event.receipt?.through !== state.cursor) {
        return "receipt";
      }
    } else if (event.resume) return "no-resume-point";
    state.held.add(by);
    if (state.held.size < (order.quorum ?? 1)) return "held";
    state.held.clear();
    state.halted = false;
    c.attempts++;

    // A complete signed order burns a single attempt. A per-stage failure
    // preserves its prefix. An all-atomic failure discards all staged writes.
    const atomic = order.mode === "all-atomic";
    let staged = balances;
    for (let i = state.cursor; i < order.stages.length; i++) {
      const stage = order.stages[i];
      const denied = stage.legs.some(leg =>
        (leg.kind === "transfer" && registry?.[leg.unit]?.transferable === false) ||
        (leg.kind === "revocation" && (by !== "operator" || leg.to !== "revoked")));
      const stopped = !atomic && event.stopBefore === i;
      const condition = denied || at < (stage.opens ?? 0);
      if (!stopped && !condition) staged = move(staged, stage.legs, at);
      if (stopped || condition || !staged) {
        state.halted = !atomic;
        if (stopped) return "stopped@" + i;
        const kind = condition ? "condition" : "leg";
        c[kind]++;
        return kind + "@" + i;
      }
      if (!atomic) {
        balances = staged;
        state.cursor = i + 1;
      }
    }
    if (atomic) balances = staged;
    state.cursor = 0;
    c.successes++;
    return "settled";
  }

  // Virtual time jumps directly between deliveries, including simultaneous
  // submissions forced into a recorded order by rank.
  for (const event of [...events].sort((a, b) => a.at - b.at || a.rank - b.rank)) {
    journal.push([event.id, execute(event)]);
  }
  return { balances, counts, journal };
}
