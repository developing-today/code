// #32554. The seller offer and its acceptance are already signed. The
// private host selects the order for this reader and app. Only the library
// can supply the second, payment-specific intent via its authorized caller.
import { boundApp } from "./app-policy.mjs";
import { commitment, verifies } from "./signing.mjs";
import { requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "app-order-unavailable");
// Scoped to one reference host and its serialized order lane. Neither a
// signed offer nor a captured app proposal opens another payment session.
const paying = new WeakMap();

export function activeAppPurchase(orders, order, intent) {
  const permit = paying.get(orders)?.get(order.id);
  return !!permit && permit.hash === commitment("intent", intent) && permit.current() === true;
}

export function appMarketplace({ env, orders, sequence, receipt, deliver }, orderFor) {
  check(typeof orderFor === "function");
  function selection({ app, world, key, account, unit, listing_id }) {
    const scope = Object.freeze({ app, world, key, account, unit, listing_id });
    const id = orderFor(scope);
    const order = orders.head(id);
    check(order?.buyer === account && order.unit === unit && order.listing?.id === listing_id &&
      order.fulfilment === "instant-digital");
    const binding = boundApp(env.APP_BINDINGS, app);
    check(binding.world === world && binding.key === key);
    const current = () => env.MARKET_ORDERS === orders && orderFor(scope) === id &&
      boundApp(env.APP_BINDINGS, app).binding_id === binding.binding_id;
    check(current() && orders.canFund(order) && !receipt(order));
    return { order, current };
  }

  function projection({ id, unit, listing_id, seller, amount, fee, valid_until }) {
    return { unit, listing_id, seller, amount, fee, valid_until, quote_id: id, order_id: id };
  }

  async function quote(signed) {
    const { request, signer, signature } = structuredClone(signed);
    check(request.kind === "quote" && signer === request.key &&
      await verifies(signer, signature, "currency-call", request));
    return projection(selection(request).order);
  }

  function resolve({ app, world, key, account, unit, quote_id }) {
    const listing_id = orders.head(quote_id)?.listing_id;
    const { order } = selection({ app, world, key, account, unit, listing_id });
    check(order.id === quote_id);
    return projection(order);
  }

  async function purchase(proof, submit) {
    const { intent } = structuredClone(proof);
    const [op] = intent.ops;
    check(intent.ops.length === 1 && op.kind === "marketplace-order" && typeof submit === "function");
    return sequence(op.order_id, async () => {
      const { order, current } = selection({ ...op.proposal, account: intent.caller,
        unit: intent.unit, listing_id: op.listing_id });
      check(order.id === op.order_id && await orders.verify(order.id) && current() && orders.canFund(order));
      if (!paying.has(orders)) paying.set(orders, new Map());
      const lane = paying.get(orders);
      check(!lane.has(order.id));
      const hash = commitment("intent", intent);
      lane.set(order.id, { hash, current });
      try {
        check(await submit() === "success" && receipt(order)?.intent_hash === hash);
      } finally { lane.delete(order.id); }
      // Fulfilment can resume through marketHost.recover after any lost reply.
      const completed = await deliver(order);
      check(current());
      return { order_id: completed.id };
    });
  }

  return Object.freeze({ quote, resolve, purchase });
}
