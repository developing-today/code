// #32541. All three journals are private and independently replayable.
// A screened case is the immediate stop. Appending the corresponding
// escrow facts and settling are retryable effects of that signed state.
import { CaseRouting } from "./case-routing.mjs";
import { OrderCases } from "./order-cases.mjs";
import { requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "market-case-unavailable");

export function marketCases(storage, { env, market, actor, operator, sign, worldOf, administrator,
  evidence, newEvidence, namespaceControl, takedown, ceiling, now = Date.now }) {
  const { orders, grants } = market;
  check(env.MARKET_ORDERS === orders);
  const routes = new CaseRouting(storage, { registry: env.CURRENCY_REGISTRY, orders, operator, worldOf,
    administrator, ledger: actor, filing: id => cases.filing(id), namespaceControl, takedown, ceiling, now });
  const cases = new OrderCases(storage, { orders, operator, sign, routes, evidence, newEvidence, now,
    exposure(order) {
      if (order.fulfilment === "instant-digital")
        return { remaining: order.amount, entitlements: grants.ids(order.id) };
      return env.MARKET_ESCROW.exposure(order);
    } });

  function current() {
    check(env.MARKET_ORDERS === orders && env.MARKET_CASES === service && env.CASE_ROUTING === routes);
  }
  async function sync(id) {
    current();
    const saved = cases.snapshot(id);
    check(saved && await cases.verify(id));
    current();
    if (!saved.blocked || saved.instant) return saved;
    const order = orders.head(id);
    check(saved.funding === order.funding && routes.requireCase(order, saved.id));
    await env.MARKET_ESCROW.settle(id);
    return cases.snapshot(id);
  }
  async function commit(input) {
    current();
    const event = await cases.commit(input);
    await sync(event.record.order);
    return event;
  }
  const service = Object.freeze({ orders, cases, routes, commit, sync });
  env.CASE_ROUTING = routes;
  env.MARKET_CASES = service;
  return service;
}
