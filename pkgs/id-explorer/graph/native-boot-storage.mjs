// Trusted native host only. The boot cache owns encryption, identity,
// authority and pinning. This adapter knows only opaque names and bytes.
import { AsyncLocalStorage } from "node:async_hooks";
import { isAbsolute } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as sleep } from "node:timers/promises";

const namespace = /^id\.boot-cache\/v1:[a-f0-9]{64}:$/;
const member = /^(?:inventory|catalog|(?:last:)?[a-f0-9]{64})$/;

function requireHost(ok) {
  if (!ok) throw Error("invalid native boot cache operation");
}

// A short SQLite transaction for each inventory operation. Do not hold
// the lock across remote calls. An independent process uses the same lock.
export function nativeBootStorage(path, { waitMs = 5000 } = {}) {
  requireHost(isAbsolute(path) && Number.isSafeInteger(waitMs) && waitMs >= 0 && waitMs <= 30000);
  const db = new DatabaseSync(path);
  const context = new AsyncLocalStorage();
  let read, write, remove;
  function prepare() {
    if (remove) return;
    db.exec("CREATE TABLE IF NOT EXISTS objects (key TEXT PRIMARY KEY, value BLOB NOT NULL)");
    read = db.prepare("SELECT value FROM objects WHERE key = ?");
    write = db.prepare("INSERT OR REPLACE INTO objects VALUES (?,?)");
    remove = db.prepare("DELETE FROM objects WHERE key = ?");
  }
  let active, closed = false, queued = 0;
  function check(key) {
    requireHost(active && context.getStore() === active && typeof key === "string" &&
      key.startsWith(active.prefix) && member.test(key.slice(active.prefix.length)));
  }
  const objects = Object.freeze({
    get(key) {
      check(key);
      return read.get(key)?.value;
    },
    set(key, value) {
      check(key);
      requireHost(value instanceof Uint8Array && value.length >= 28);
      write.run(key, value);
    },
    delete(key) {
      check(key);
      remove.run(key);
    },
  });

  async function begin(prefix) {
    const deadline = performance.now() + waitMs;
    for (;;) {
      if (!active) {
        try {
          db.exec("BEGIN EXCLUSIVE");
          active = { prefix };
          return;
        } catch (error) {
          if (error.errcode !== 5) throw error; // SQLITE_BUSY
        }
      }
      const left = deadline - performance.now();
      if (left <= 0) throw Error("native boot cache busy");
      await sleep(Math.min(10, left));
    }
  }
  async function exclusive(prefix, operation) {
    requireHost(!closed && queued < 64 && typeof prefix === "string" &&
      namespace.test(prefix) && typeof operation === "function" && !context.getStore());
    queued++;
    try {
      await begin(prefix);
      try {
        // Schema creation and statement preparation need the same bounded
        // wait as an ordinary write. A concurrent writer may still be
        // committing when another process first opens this file.
        prepare();
        const result = await context.run(active, operation);
        db.exec("COMMIT");
        return result;
      } catch (error) {
        read = write = remove = undefined;
        if (db.isTransaction) db.exec("ROLLBACK");
        throw error;
      } finally {
        active = undefined;
      }
    } finally {
      queued--;
    }
  }
  return Object.freeze({ objects, exclusive, close() {
    requireHost(!queued);
    if (!closed) db.close();
    closed = true;
  } });
}
