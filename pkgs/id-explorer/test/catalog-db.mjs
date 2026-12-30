import { DatabaseSync } from "node:sqlite";

// Mirror the Durable Object SQL subset used by Catalog. Node binds typed
// arrays and returns Uint8Array values where the Worker uses ArrayBuffers.
export function catalogDb(filename = ":memory:") {
  let db = new DatabaseSync(filename);
  return {
    sql: {
      exec(query, ...args) {
        const rows = db.prepare(query).all(...args.map(value =>
          value instanceof ArrayBuffer ? new Uint8Array(value) : value));
        return {
          toArray: () => rows.map(row => Object.fromEntries(Object.entries(row).map(([key, value]) =>
            [key, value instanceof Uint8Array ? value.slice().buffer : value]))),
        };
      },
    },
    transactionSync(fn) {
      db.exec("BEGIN");
      try {
        const result = fn();
        db.exec("COMMIT");
        return result;
      } catch (error) {
        db.exec("ROLLBACK");
        throw error;
      }
    },
    reopen() {
      if (filename === ":memory:") throw Error("Use a disposable file-backed catalog");
      db.close();
      db = new DatabaseSync(filename);
    },
    close: () => db.close(),
  };
}
