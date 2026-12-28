// Trusted harness adapter. Never persist an approval or private account
// key in the browser. A failed catalog read must not imply absence.
import { transactionNotifications, transactionPreferenceSchema } from "./notification-policy.mjs";

const check = ok => { if (!ok) throw Error("notification-record"); };

export function signedNotificationStore({ actor, namespace, era, wallet, sign, call }) {
  const request = (data, signal) => call("notifications", { owner: actor, ...data }, signal);
  async function latest(user, signal) {
    signal.throwIfAborted();
    check(user === wallet);
    const state = await request({ op: "transaction-preference", wallet }, signal);
    signal.throwIfAborted();
    check(state && Number.isSafeInteger(state.revision) && state.revision >= 0 &&
      (state.revision === 0 ? state.id === null : typeof state.id === "string"));
    return state;
  }
  return Object.freeze({
    signed: true,
    async read(user, signal) {
      const { enabled, mode, revision } = await latest(user, signal);
      if (revision === 0) return undefined;
      return { schema: transactionPreferenceSchema, user, enabled, mode, revision };
    },
    async initial(user, signal) {
      // Preserve an existing opt-out on this device until an explicit
      // account save. No new decision is signed by opening the inbox.
      return transactionNotifications({ user, signal }).read();
    },
    async commit(user, expected, next, signal) {
      const prior = await latest(user, signal);
      if (prior.revision !== expected) return false;
      check(next.user === wallet && next.revision === expected + 1 && next.schema === transactionPreferenceSchema);
      const { enabled, mode, revision } = next;
      const data = { wallet, enabled, mode, revision, previous: prior.id };
      const signed = await sign({ schema: "id.namespace.control/v1", actor, namespace, era,
        operation: "set-transaction-notifications", at: Date.now(), nonce: crypto.randomUUID(), data }, signal);
      signal.throwIfAborted();
      const saved = await request({ op: "set-transaction-preference", signed }, signal);
      signal.throwIfAborted();
      return !!saved.id && saved.enabled === enabled && saved.mode === mode && saved.revision === revision;
    },
  });
}
