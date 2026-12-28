// Scope data in the signed admission. A library pin or a balance view
// alone is never spend authority. Values are minor units, never floats.
import { amountOf, identifier } from "../../src/payments/stage.mjs";
import { check } from "./instrument.mjs";

const graph = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
export const paymentOp = op => op === "currency.charge" || op === "currency.balance.read";
export const paymentKey = ({ op, currency }) => op + "/" + currency;
export function paymentLabel(key) {
  if (key.startsWith("currency.charge/")) return "Allow charges in " + key.slice("currency.charge/".length);
  if (key.startsWith("currency.balance.read/")) return "Read your balance in " + key.slice("currency.balance.read/".length);
  return null;
}

export function paymentScope(input) {
  const { op, currency, app, world, path, expires, per_tx, total, approval } = input;
  check(paymentOp(op) && identifier(currency) && graph(app) && graph(world) &&
    Array.isArray(path) && path.every(p => identifier(p) && p !== "." && p !== "..") &&
    path.join("/").length <= 256 && Number.isSafeInteger(expires) && expires > 0 &&
    expires <= 8_640_000_000_000_000, "capability");
  const scope = { op, currency, app, world, path: Object.freeze([...path]), expires };
  if (op === "currency.charge") {
    try {
      check(amountOf(per_tx) <= amountOf(total) &&
        (approval === "always" || approval === "standing" || amountOf(approval) < amountOf(per_tx)), "capability");
    } catch { check(false, "capability"); }
    Object.assign(scope, { per_tx, total, approval });
    if (Object.hasOwn(input, "purpose")) {
      check(identifier(input.purpose), "capability");
      scope.purpose = input.purpose;
    }
    if (Object.hasOwn(input, "rateLimit") || Object.hasOwn(input, "rateWindowMs")) {
      const { rateLimit, rateWindowMs } = input;
      check(Number.isSafeInteger(rateLimit) && rateLimit > 0 && Number.isSafeInteger(rateWindowMs) &&
        rateWindowMs > 0, "capability");
      Object.assign(scope, { rateLimit, rateWindowMs });
    }
  }
  check(Object.getPrototypeOf(input) === Object.prototype && Object.keys(scope).length === Object.keys(input).length &&
    Object.keys(scope).every(k => Object.hasOwn(input, k)), "capability");
  return Object.freeze(scope);
}

export function narrower(scope, choice) {
  try {
    const { per_tx, total } = choice;
    return scope?.op === "currency.charge" && Object.keys(choice).length === 2 &&
      amountOf(per_tx) <= amountOf(scope.per_tx) && amountOf(total) <= amountOf(scope.total) &&
      amountOf(per_tx) <= amountOf(total);
  } catch { return false; }
}

export function paymentTerms(scope) {
  const { app, world, path, per_tx, total, approval } = scope;
  const terms = !per_tx ? "Balance only. Cannot spend." :
    "Minor units • " + per_tx + " per charge • " + total + " in total • " +
      (approval === "standing" ? "No further confirmation" :
        approval === "always" ? "Confirm each charge" : "Confirm above " + approval);
  const rate = scope.rateLimit === undefined ? [] :
    ["Charge limit " + scope.rateLimit + " per fixed " + scope.rateWindowMs + " ms window from Unix epoch"];
  return [terms, ...(scope.purpose ? ["Only for " + scope.purpose] : []), ...rate,
    "App " + app, "World " + world, "Path /" + path.join("/"),
    "Until " + new Date(scope.expires).toISOString()].join(" · ");
}
