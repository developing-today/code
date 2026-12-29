// #32556. Direct wallet read only. The verified pair comes from the
// issuer's registry, never a caller-provided account or list of units.
import { paymentTokenHash } from "./authority.mjs";
import { createCurrencyLibrary } from "./currency-library.mjs";
import { isProvisionalPolicy } from "./provisional-policy.mjs";
import { registeredPolicy } from "./registered-unit.mjs";
import { commitment } from "./signing.mjs";
import { publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "wallet-balances-unavailable");

export async function walletBalances({ env, policy }, { buyer, current, token }) {
  check(isProvisionalPolicy(policy) && publicKey(buyer) && current() === true && typeof token === "function");
  const units = [policy.currency, policy.provisional];
  const grants = new Map();
  function registration(unit) {
    const entry = env.CURRENCY_REGISTRY.head(unit);
    const live = registeredPolicy(env, unit);
    const main = unit === policy.currency;
    check(entry.unit === unit && entry.namespace === policy.namespace && entry.issuer === policy.owner &&
      entry.id === live.currency_id && entry.head === live.registry_head && live.operator === policy.owner &&
      entry.kind === (main ? "platform" : "provisional") &&
      entry.label === (main ? policy.currencyLabel : policy.label) &&
      (main || (entry.transferable === false && live.provisional_policy === policy.id)));
    return entry;
  }
  const entries = units.map(registration);
  const pin = (unit, hash) => {
    const caller = env.PAYMENT_CALLERS[hash];
    check(caller.revoked === false && caller.expires > Date.now() &&
      caller.chain.every(item => item.grant.valid_until > Date.now()));
    return commitment("currency-context", { caller, policy: registeredPolicy(env, unit) });
  };
  const { wallet } = createCurrencyLibrary({
    env, policy: unit => env.LEDGER_UNITS[unit], user: () => current() === true && buyer,
    async token(request) {
      const { account, unit, scope } = request;
      check(account === buyer && units.includes(unit) && scope === "account" && current() === true);
      const value = await token(request);
      const hash = await paymentTokenHash(value);
      grants.set(unit, { hash, snapshot: pin(unit, hash) });
      return value;
    },
  });
  const rows = await Promise.all(units.map(unit => wallet.balance.readOwn({ unit })));
  // Each read has its own library authorization. Recheck both at the
  // common display boundary, including the one that completed first.
  check(current() === true);
  return Object.freeze(rows.map(({ unit, available, held }, index) => {
    const { hash, snapshot } = grants.get(unit);
    const { label, status, head } = registration(unit);
    check(units[index] === unit && entries[index].head === head && pin(unit, hash) === snapshot);
    return Object.freeze({ unit, label, status, available, held });
  }));
}
