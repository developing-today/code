// Private harness preferences (#32438). Never pass this account, adapter
// or session to a guest. No transaction payload, delivery or signing here.
const schema = "id.host.transaction-notifications/v1";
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
    if (row === undefined) return snapshot({ enabled: true, mode: "all", revision: 0 });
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

// Device-local host adapter. Compare and put in one IDB transaction so
// stale tabs cannot undo a newer choice. A request success is not a commit.
export function browserNotificationStore() {
  function access(user, signal, expected, next) {
    if (signal.aborted) return Promise.reject(Error("session-ended"));
    return new Promise((resolve, reject) => {
      const request = indexedDB.open("id.host.transaction-notifications", 1);
      let blocked = false;
      const fail = () => reject(Error("notification-storage"));
      request.onerror = fail;
      request.onblocked = () => { blocked = true; fail(); };
      request.onupgradeneeded = () => request.result.createObjectStore("preferences");
      request.onsuccess = () => {
        const db = request.result;
        try {
          if (blocked || signal.aborted) return fail();
          const tx = db.transaction("preferences", next ? "readwrite" : "readonly", { durability: "strict" });
          const abort = () => { try { tx.abort(); } catch { /* Commit already finished. */ } };
          const clear = () => signal.removeEventListener("abort", abort);
          signal.addEventListener("abort", abort, { once: true });
          tx.onabort = () => { clear(); fail(); };
          const rows = tx.objectStore("preferences");
          const read = rows.openCursor(user);
          let result;
          read.onsuccess = () => {
            // Distinguish a missing row from a stored null/undefined.
            const current = read.result ? read.result.value ?? null : undefined;
            if (!next) { result = current; return; }
            result = current === undefined ? expected === 0 :
              current?.user === user && current.schema === schema && current.revision === expected;
            if (result) rows.put(next, user);
          };
          tx.oncomplete = () => { clear(); resolve(result); };
        } catch { fail(); }
        finally { db.close(); }
      };
    });
  }
  return Object.freeze({
    read: (user, signal) => access(user, signal),
    commit: (user, expected, next, signal) => access(user, signal, expected, next),
  });
}
