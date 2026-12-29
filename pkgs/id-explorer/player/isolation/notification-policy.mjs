import { browserPreferenceStore } from "./preference-store.mjs";
// Private harness preferences (#32438). Never pass this account, adapter
// or session to a guest. No transaction payload, delivery or signing here.
const schema = "id.host.transaction-notifications/v1";
export { schema as transactionPreferenceSchema };
const modes = ["all", "failures", "multi-stage", "offline-party"];

function validate({ enabled, mode }) {
  if (typeof enabled !== "boolean" || !modes.includes(mode)) throw Error("notification-choice");
}

// Trusted transaction facts only. Unknown presence never means offline.
export function matchesTransaction(choice, { failed, multiStage, offlineParty }) {
  validate(choice);
  return choice.enabled && (choice.mode === "all" ||
    (choice.mode === "failures" && failed === true) ||
    (choice.mode === "multi-stage" && multiStage === true) ||
    (choice.mode === "offline-party" && offlineParty === true));
}

export function transactionNotifications({ user, signal, store = browserNotificationStore() }) {
  if (typeof user !== "string" || !user.trim() || user.length > 128 || !(signal instanceof AbortSignal))
    throw Error("notification-session");
  const issued = new WeakSet();
  function live() {
    if (signal.aborted) throw Error("session-ended");
  }
  function snapshot({ enabled, mode, revision }) {
    const result = Object.freeze({ enabled, mode, revision });
    issued.add(result);
    return result;
  }
  async function read() {
    live();
    const row = await store.read(user, signal);
    live();
    // Only an absent row gets defaults. A damaged record or failed read
    // cannot silently turn notifications back on.
    if (row === undefined) {
      const initial = store.initial ? await store.initial(user, signal) : { enabled: true, mode: "all" };
      live();
      validate(initial);
      return snapshot({ ...initial, revision: 0 });
    }
    if (row?.schema !== schema || row.user !== user || !Number.isSafeInteger(row.revision) || row.revision < 1)
      throw Error("notification-record");
    validate(row);
    return snapshot(row);
  }
  async function save(previous, { enabled, mode }) {
    live();
    if (!issued.has(previous) || previous.revision >= Number.MAX_SAFE_INTEGER) throw Error("notification-snapshot");
    validate({ enabled, mode });
    const row = Object.freeze({ schema, user, enabled, mode, revision: previous.revision + 1 });
    const committed = await store.commit(user, previous.revision, row, signal);
    live();
    if (committed !== true) throw Error("notification-conflict");
    return snapshot(row);
  }
  return Object.freeze({ read, save });
}

export function browserNotificationStore() {
  return browserPreferenceStore("id.host.transaction-notifications", schema);
}
