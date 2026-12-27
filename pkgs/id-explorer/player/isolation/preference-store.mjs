// Device-local host adapter. Compare and put in one IDB transaction so
// stale tabs cannot undo a newer choice. A request success is not a commit.
export function browserPreferenceStore(database, schema) {
  function access(user, signal, expected, next) {
    if (signal.aborted) return Promise.reject(Error("session-ended"));
    return new Promise((resolve, reject) => {
      const request = indexedDB.open(database, 1);
      let blocked = false;
      const fail = () => reject(Error("preference-storage"));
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
