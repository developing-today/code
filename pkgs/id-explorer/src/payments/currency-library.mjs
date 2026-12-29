// Private host boundary. Give an isolated app only the methods of .app.
// The wallet, caller tokens, key custody and confirmation UI stay in host code.
import { paymentAuthority, paymentTokenHash } from "./authority.mjs";
import { checkProvisionalCall, provisionalService } from "./provisional-gate.mjs";
import { appEscrowNonce } from "./app-escrow.mjs";
import { appPolicy, shopPayment } from "./app-policy.mjs";
import { appBinding, checkScope } from "./capability-conditions.mjs";
import { graphId } from "./evidence.mjs";
import { marketSubmission } from "./market-payment.mjs";
import { commitment, evaluateCapability, verifies, verifyParties } from "./signing.mjs";
import { amountOf, identifier, publicKey } from "./stage.mjs";

function check(value) {
  if (!value) throw Error("Invalid currency request");
}

function input(request, fields) {
  check(request && Object.getPrototypeOf(request) === Object.prototype);
  const result = {};
  for (const name of Reflect.ownKeys(request)) {
    const field = Object.getOwnPropertyDescriptor(request, name);
    check(fields.includes(name) && field.enumerable && Object.hasOwn(field, "value") &&
      ["string", "number"].includes(typeof field.value));
    result[name] = field.value;
  }
  check(identifier(result.unit) && result.unit !== "." && result.unit !== "..");
  if (fields.includes("idempotency_key")) {
    check(identifier(result.idempotency_key) && Number.isSafeInteger(result.valid_until) &&
      Date.now() < result.valid_until);
  }
  if (fields.includes("amount")) amountOf(result.amount);
  if (fields.includes("to")) check(publicKey(result.to));
  if (result.purpose !== undefined) check(identifier(result.purpose));
  return Object.freeze(result);
}

const mutation = ["unit", "idempotency_key", "valid_until"];
const expose = fn => async request => {
  try {
    return await fn(request);
  } catch {
    // Never forward a Worker response, balance, capability, prompt detail or
    // privileged adapter error. Denial is not a funds-availability answer.
    throw Error("Currency request denied");
  }
};
const direct = id => ({ mode: "direct", signer: id, principal: id });
const appRef = app => ({ app: app.id, world: app.world, key: app.key });
const same = (a, b) => commitment("currency-context", a) === commitment("currency-context", b);
const clone = value => structuredClone(value);

function intentFor(request, app, caller, op) {
  const { unit, idempotency_key, valid_until } = request;
  const submission_id = op.kind === "marketplace-order" ? marketSubmission(op.order_id, idempotency_key) :
    commitment("submission", { app: app.id, world: app.world, caller, unit, idempotency_key }).split(".").at(-1);
  return { unit, caller, idempotency_key, valid_until, submission_id, ops: [op] };
}

function feeFor(amount, { bps, flat } = { bps: 0, flat: "0" }) {
  check(Number.isInteger(bps) && bps >= 0 && bps <= 10000);
  const fee = amountOf(amount) * BigInt(bps) / 10000n + amountOf(flat, true);
  check(fee <= amountOf(amount));
  return String(fee);
}

export function createCurrencyLibrary(host) {
  async function current(unit, needsApp = true, needsUser = true, shop = false) {
    const app = needsApp ? clone(await host.app()) : null;
    const user = needsUser ? await host.user() : null;
    const base = clone(await host.policy(unit));
    check(publicKey(base?.authority) && Object.hasOwn(host.env.LEDGER_UNITS, unit) &&
      same(base, host.env.LEDGER_UNITS[unit]));
    const live = appPolicy(host.env, unit, { app, account: user });
    const policy = clone(live.policy);
    provisionalService(host.env, unit, policy);
    if (needsUser) check(publicKey(user) && !policy.disabled_keys?.includes(user) &&
      !Object.hasOwn(policy.apps ?? {}, user));
    if (needsApp) {
      check(app?.active === true);
      checkScope(appBinding(policy, app.key), app.id, app.world, app.path);
    }
    return { app, user, unit, policy, bindings: live.bindings,
      ...(shop && { shop: shopPayment(host.env, app.world, unit) }) };
  }

  async function refresh(ctx, expiry) {
    const next = await current(ctx.unit, !!ctx.app, !!ctx.user, Object.hasOwn(ctx, "shop"));
    check(same(ctx, next) && (expiry === undefined || Date.now() < expiry));
  }

  async function appProof(app, domain, body) {
    const signature = await host.signApp(app.id, app.key, domain, clone(body));
    check(await verifies(app.key, signature, domain, body));
    return { signer: app.key, signature };
  }

  async function approve(ctx, account, intent, role, proposal) {
    await refresh(ctx, intent.valid_until);
    const signature = await host.confirm(account, clone(intent), {
      app: ctx.app.id, world: ctx.app.world, role, purpose: intent.ops[0].kind, proposal: clone(proposal),
      ...(["purchase", "marketplace-order"].includes(intent.ops[0].kind) &&
        { appKey: ctx.app.key, path: [...ctx.app.path] }),
    });
    check(await verifies(account, signature, "intent", intent));
    return { signer: account, signature };
  }

  async function access(ctx, account, kind, details = {}) {
    const { app, unit, policy } = ctx;
    const chain = clone(await host.capability({ app: app.id, world: app.world, account, unit, kind }));
    const result = await evaluateCapability({ chain, app, account, unit, policy, kind, ...details, now: Date.now() });
    return { ...result, chain };
  }

  async function call(ctx, account, proposal, checkAccess) {
    const { unit } = ctx;
    const scope = proposal ? "submit" : "account";
    const token = await host.token({ account, unit, scope });
    check(typeof token === "string" && /^idp_[0-9a-f]{64}$/.test(token));
    const credential = host.env.PAYMENT_CALLERS[await paymentTokenHash(token)];
    check(credential?.role === "library" && credential.account === account && credential.unit === unit);
    if (checkAccess) await checkAccess();
    if (proposal) await verifyParties(proposal, ctx.policy, Date.now());
    await refresh(ctx, proposal?.intent.valid_until);
    const request = new Request("https://payments.internal/payments/" + unit + "/" + scope, {
      headers: { authorization: "Bearer " + token, "content-type": "application/json" },
      method: proposal ? "POST" : "GET", body: proposal ? JSON.stringify(proposal) : undefined,
    });
    const response = await paymentAuthority(request, host.env);
    check(response.ok);
    const data = await response.json();
    if (proposal) {
      const { signature, ops, reversed_by, ...record } = data;
      const intentHash = commitment("intent", proposal.intent);
      check(record.unit === unit && record.authority === ctx.policy.authority &&
        record.intent_hash === intentHash && record.submission_id === proposal.intent.submission_id &&
        record.tx_id === commitment("transaction", { unit, caller: account,
          nonce: proposal.intent.idempotency_key, intentHash }) &&
        await verifies(record.authority, signature, "outputs", record));
      if (record.status === "failed" && record.reason === "insufficient-funds") return "insufficient-funds";
      check(record.status === "settled");
      return "success";
    }
    check(data.id === account);
    amountOf(data.available, true);
    amountOf(data.held, true);
    if (checkAccess) await checkAccess();
    await refresh(ctx);
    return Object.freeze({ unit, available: data.available, held: data.held });
  }

  function move(kind) {
    return expose(async request => {
      const transfer = kind === "transfer", treasury = kind === "grant";
      const req = input(request, [...mutation, "amount", ...(kind === "charge" ? [] : ["to"]),
        ...(transfer ? [] : ["purpose"])]);
      const { unit, amount, purpose } = req;
      const ctx = await current(unit, true, !treasury, kind === "charge");
      const { app, user, policy } = ctx;
      const from = treasury ? app.key : user, to = kind === "charge" ? app.key : req.to;
      check(from !== to && !policy.disabled_keys?.includes(to) &&
        (kind === "charge" || !Object.hasOwn(policy.apps, to)));
      check(!policy.currency_frozen);
      if (policy.provisional_policy) check(kind === "charge");
      const fee = feeFor(amount, policy.fees);
      if (transfer) {
        check(policy.transferable === true);
        const op = { kind, from, to, amount, fee, actor: direct(from), proposal: appRef(app) };
        const intent = intentFor(req, app, from, op);
        const proposal = await appProof(app, "proposal", intent);
        const sender = await approve(ctx, from, intent, "sender", proposal);
        const recipient = await approve(ctx, to, intent, "recipient", proposal);
        return call(ctx, from, { intent, signatures: [sender, recipient], proposals: [proposal] });
      }
      const details = { amount, to, ...(purpose !== undefined && { purpose }) };
      const grant = await access(ctx, from, kind, details);
      const op = { kind, from, ...details, fee, path: app.path, actor: grant.actor };
      const intent = intentFor(req, app, from, op);
      checkProvisionalCall(host.env, unit, policy, op, intent);
      const signatures = [await appProof(app, "intent", intent)];
      if (grant.approval) {
        check(!treasury);
        signatures.push(await approve(ctx, from, intent, "payer", null));
      }
      return call(ctx, from, { intent, signatures, chains: [grant.chain] },
        async () => check(same(grant, await access(ctx, from, kind, details))));
    });
  }

  const read = expose(async request => {
    const { unit, account } = input(request, ["unit", "account"]);
    check(publicKey(account));
    const ctx = await current(unit, true, false);
    const grant = await access(ctx, account, "balance.read");
    await appProof(ctx.app, "currency-call", { ...appRef(ctx.app), kind: "balance.read", unit, account,
      chain_hash: commitment("chain", grant.chain) });
    return call(ctx, account, null,
      async () => check(same(grant, await access(ctx, account, "balance.read"))));
  });

  const readOwn = expose(async request => {
    const { unit } = input(request, ["unit"]);
    const ctx = await current(unit, false);
    return call(ctx, ctx.user);
  });

  // These adapters own listing resolution, order admission, escrow terms
  // and settlement. An app proposal alone never opens or releases a hold.
  async function propose(ctx, kind, fields) {
    const request = { ...appRef(ctx.app), account: ctx.user, kind, ...fields };
    const proof = await appProof(ctx.app, "currency-call", request);
    await refresh(ctx, fields.valid_until);
    return { request, ...proof };
  }

  function publicQuote(value, unit) {
    const { quote_id, listing_id, seller, amount, valid_until } = value;
    check(value.unit === unit && graphId(quote_id) && graphId(listing_id) && publicKey(seller) &&
      Number.isSafeInteger(valid_until) && valid_until > Date.now());
    amountOf(amount);
    const quote = { unit, quote_id, listing_id, seller, amount, valid_until };
    // A private order quote pins the fee and both parties' acceptance.
    // A proposal-only adapter has no authority to use this funding path.
    if (Object.hasOwn(value, "order_id")) {
      check(value.order_id === quote_id && amountOf(value.fee, true) <= amountOf(amount));
      return Object.freeze({ ...quote, order_id: quote_id, fee: value.fee });
    }
    return Object.freeze(quote);
  }

  const quote = expose(async request => {
    const req = input(request, ["unit", "listing_id"]);
    check(graphId(req.listing_id));
    const ctx = await current(req.unit, true, true, true);
    const proposal = await propose(ctx, "quote", req);
    const value = publicQuote(await host.marketplace.quote(proposal), req.unit);
    check(value.listing_id === req.listing_id);
    await refresh(ctx, value.valid_until);
    return value;
  });

  const purchase = expose(async request => {
    const req = input(request, [...mutation, "quote_id", "mode"]);
    const { unit, quote_id, mode } = req;
    check(graphId(quote_id) && ["direct", "delegated"].includes(mode));
    const ctx = await current(unit, true, true, true);
    check(!ctx.policy.currency_frozen);
    const { app, user } = ctx;
    const resolve = async () => publicQuote(await host.marketplace.resolve({
      ...appRef(app), account: user, unit, quote_id,
    }), unit);
    const item = await resolve();
    check(item.quote_id === quote_id && req.valid_until <= item.valid_until && user !== item.seller &&
      !ctx.policy.disabled_keys?.includes(item.seller));
    await refresh(ctx, req.valid_until);
    const checkout = item.order_id !== undefined;
    check(checkout || !ctx.policy.provisional_policy);
    const details = { to: item.seller, amount: item.amount };
    const grant = mode === "delegated" ? await access(ctx, user, "purchase", details) : null;
    const op = { from: user, ...details, listing_id: item.listing_id,
      ...(checkout ? { kind: "marketplace-order", order_id: item.order_id, fee: item.fee } :
        { kind: "purchase", quote_id }),
      actor: grant?.actor ?? direct(user), proposal: appRef(app), path: app.path };
    const intent = intentFor(req, app, user, op);
    const proposal = await appProof(app, "proposal", intent);
    const signatures = grant ? [await appProof(app, "intent", intent)] : [];
    if (!grant || grant.approval) signatures.push(await approve(ctx, user, intent, "payer", proposal));
    // The order service still admits the exact signed intent atomically.
    // Never forward an approval if the quote changed while the wallet was open.
    check(same(item, await resolve()));
    if (grant) check(same(grant, await access(ctx, user, "purchase", details)));
    await refresh(ctx, req.valid_until);
    const proof = { intent, signatures, proposals: [proposal], chains: grant ? [grant.chain] : [] };
    if (checkout) {
      // Keep the wallet credential inside call(). The adapter may request
      // this exact submission, never supply an alternate intent or grant.
      let started = false, paid = false;
      const submit = async () => {
        check(!started);
        started = true;
        const status = await call(ctx, user, proof, async () => {
          check(same(item, await resolve()));
          if (grant) check(same(grant, await access(ctx, user, "purchase", details)));
        });
        paid = status === "success";
        return status;
      };
      const result = await host.marketplace.purchase(clone(proof), submit);
      check(paid && result.order_id === item.order_id);
      return Object.freeze({ order_id: item.order_id });
    }
    const result = await host.marketplace.purchase(proof);
    check(graphId(result.order_id));
    return Object.freeze({ order_id: result.order_id });
  });

  const escrow = action => expose(async request => {
    const req = input(request, [...mutation, "order_id"]);
    check(graphId(req.order_id));
    const ctx = await current(req.unit);
    check(!ctx.policy.provisional_policy && !ctx.policy.currency_frozen);
    const proposal = await propose(ctx, "escrow." + action, req);
    // An escrow host can request the selected order's exact funding
    // only. The caller token and its submit chain stay in call(). Only
    // the operator can settle a release or refund after signed evidence.
    const nonce = appEscrowNonce(proposal.request);
    let started = false;
    const submit = async signature => {
      check(action === "open" && !started && Date.now() < req.valid_until);
      started = true;
      const intent = host.env.MARKET_ESCROW.funding(req.order_id, nonce);
      check(intent.unit === ctx.unit && intent.caller === ctx.user);
      return call(ctx, ctx.user, { intent, signatures: [{ signer: ctx.user, signature }] },
        async () => check(Date.now() < req.valid_until));
    };
    const result = await host.escrow[action](proposal, submit);
    check(graphId(result.request_id));
    return Object.freeze({ request_id: result.request_id });
  });

  return Object.freeze({
    app: Object.freeze({ charge: move("charge"), grant: move("grant"), transfer: move("transfer"),
      quote, purchase, balance: Object.freeze({ read }),
      escrow: Object.freeze({ open: escrow("open"), release: escrow("release"), refund: escrow("refund") }) }),
    wallet: Object.freeze({ balance: Object.freeze({ readOwn }) }),
  });
}
