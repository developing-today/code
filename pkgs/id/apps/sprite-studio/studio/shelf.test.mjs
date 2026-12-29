import test from 'node:test';
import assert from 'node:assert/strict';

const LEGACY_KEY = 'id.sprite-studio.saved.v1';

function createMockEnv() {
  const storeData = new Map();
  let nextAddError = null;
  let activeDb = null;
  let storageData = new Map();
  let throwOnRemove = false;
  let addDelayTicks = 0;

  function makeRequest() {
    return { result: undefined, error: null };
  }

  function makeTx(mode) {
    const tx = {
      mode,
      error: null,
      oncomplete: null,
      onabort: null,
      objectStore(name) {
        assert.equal(name, 'drawings');
        return {
          getAll() {
            const req = makeRequest();
            queueMicrotask(() => {
              req.result = [...storeData.values()].map(v => structuredClone(v));
              tx.oncomplete?.();
            });
            return req;
          },
          get(key) {
            const req = makeRequest();
            queueMicrotask(() => {
              const found = storeData.get(key);
              req.result = found ? structuredClone(found) : undefined;
              tx.oncomplete?.();
            });
            return req;
          },
          add(row) {
            const req = makeRequest();
            const runAdd = () => {
              if (nextAddError) {
                const err = nextAddError;
                nextAddError = null;
                req.error = err;
                tx.error = err;
                tx.onabort?.();
                return;
              }
              if (storeData.has(row.name)) {
                const err = Object.assign(new Error('Key already exists'), { name: 'ConstraintError' });
                req.error = err;
                tx.error = null; // Also tests request?.error fallback in run()
                tx.onabort?.();
                return;
              }
              storeData.set(row.name, structuredClone(row));
              req.result = row.name;
              tx.oncomplete?.();
            };
            if (addDelayTicks > 0) {
              let ticks = addDelayTicks;
              const step = () => (--ticks > 0 ? queueMicrotask(step) : runAdd());
              queueMicrotask(step);
            } else {
              queueMicrotask(runAdd);
            }
            return req;
          },
          delete(key) {
            const req = makeRequest();
            queueMicrotask(() => {
              storeData.delete(key);
              req.result = undefined;
              tx.oncomplete?.();
            });
            return req;
          },
        };
      },
    };
    return tx;
  }

  globalThis.indexedDB = {
    open() {
      const req = { result: null, error: null, onupgradeneeded: null, onsuccess: null, onerror: null, onblocked: null };
      const db = {
        onversionchange: null,
        onclose: null,
        createObjectStore() {},
        transaction(_name, mode) { return makeTx(mode); },
        close() { this.onclose?.(); },
      };
      activeDb = db;
      req.result = db;
      queueMicrotask(() => {
        req.onupgradeneeded?.();
        req.onsuccess?.();
      });
      return req;
    },
  };

  globalThis.localStorage = {
    getItem(k) { return storageData.has(k) ? storageData.get(k) : null; },
    setItem(k, v) { storageData.set(k, String(v)); },
    removeItem(k) {
      if (throwOnRemove) throw new Error('Read-only storage');
      storageData.delete(k);
    },
  };

  return {
    storeData,
    storageData,
    setNextAddError(err) { nextAddError = err; },
    setThrowOnRemove(flag) { throwOnRemove = flag; },
    setAddDelayTicks(n) { addDelayTicks = n; },
    reset() {
      storeData.clear();
      storageData.clear();
      nextAddError = null;
      throwOnRemove = false;
      addDelayTicks = 0;
      activeDb?.onclose?.();
      activeDb = null;
      delete globalThis.idSaveSuffix;
      delete globalThis.idSaveChanged;
    },
  };
}

const env = createMockEnv();
const { readShelf, keepDrawing, deleteDrawing } = await import('./shelf.mjs');

test('oracle: readShelf migrates legacy localStorage rows into IndexedDB and clears legacy key', async () => {
  env.reset();
  const changed = [];
  globalThis.idSaveChanged = (kind, name) => changed.push([kind, name]);
  const a1 = { name: 'user/fox', width: 2, height: 2, frames: [] };
  const a2 = { name: 'user/owl', width: 2, height: 2, frames: [] };
  globalThis.localStorage.setItem(LEGACY_KEY, JSON.stringify([a1, a2]));

  const rows = await readShelf();
  assert.deepEqual(rows.map(r => r.name), ['user/fox', 'user/owl']);
  assert.equal(globalThis.localStorage.getItem(LEGACY_KEY), null);
  assert.deepEqual(changed, [['sprite', 'user/fox'], ['sprite', 'user/owl']]);
  assert.equal(env.storeData.size, 2);
});

test('oracle: concurrent readShelf migration handles ConstraintError across racing tabs without failing', async () => {
  env.reset();
  env.setAddDelayTicks(2);
  const changed = [];
  globalThis.idSaveChanged = (kind, name) => changed.push([kind, name]);
  const a1 = { name: 'user/alpha', width: 2, height: 2, frames: [] };
  const a2 = { name: 'user/beta', width: 2, height: 2, frames: [] };
  globalThis.localStorage.setItem(LEGACY_KEY, JSON.stringify([a1, a2]));

  const [tabA, tabB] = await Promise.all([readShelf(), readShelf()]);
  assert.deepEqual(tabA.map(r => r.name).sort(), ['user/alpha', 'user/beta']);
  assert.deepEqual(tabB.map(r => r.name).sort(), ['user/alpha', 'user/beta']);
  assert.equal(globalThis.localStorage.getItem(LEGACY_KEY), null);
  // Each migrated item triggers idSaveChanged exactly once across the two tabs.
  assert.equal(changed.length, 2);
  assert.deepEqual(changed.map(([, n]) => n).sort(), ['user/alpha', 'user/beta']);
});

test('oracle: ConstraintError during migration loads authoritative IDB row without clobbering newer parented data', async () => {
  env.reset();
  const oldArtwork = { name: 'user/remix', version: 1, pixels: ['#111'] };
  const newerRow = {
    name: 'user/remix',
    artwork: { name: 'user/remix', version: 2, pixels: ['#fff'] },
    parent: 'content/raw-blake3-256.abc123',
  };
  globalThis.localStorage.setItem(LEGACY_KEY, JSON.stringify([oldArtwork]));

  // Simulate another tab inserting newerRow right after getAll() returns [].
  const origOpen = globalThis.indexedDB.open;
  let injected = false;
  const origTx = env.storeData;
  const rowsPromise = (async () => {
    const origGetItem = globalThis.localStorage.getItem;
    globalThis.localStorage.getItem = k => {
      if (!injected && k === LEGACY_KEY) {
        injected = true;
        origTx.set(newerRow.name, structuredClone(newerRow));
      }
      return origGetItem(k);
    };
    try {
      return await readShelf();
    } finally {
      globalThis.localStorage.getItem = origGetItem;
    }
  })();

  const rows = await rowsPromise;
  globalThis.indexedDB.open = origOpen;
  assert.equal(rows.length, 1);
  assert.deepEqual(rows[0], newerRow);
  assert.deepEqual(env.storeData.get('user/remix'), newerRow);
});

test('oracle: non-ConstraintError aborts migration and preserves legacy localStorage data', async () => {
  env.reset();
  const a1 = { name: 'user/keep-me', width: 2, height: 2, frames: [] };
  const raw = JSON.stringify([a1]);
  globalThis.localStorage.setItem(LEGACY_KEY, raw);
  env.setNextAddError(Object.assign(new Error('Quota exceeded'), { name: 'QuotaExceededError' }));

  await assert.rejects(() => readShelf(), err => err?.name === 'QuotaExceededError');
  assert.equal(globalThis.localStorage.getItem(LEGACY_KEY), raw);
});

test('oracle: localStorage.removeItem failure after migration does not reject readShelf', async () => {
  env.reset();
  env.setThrowOnRemove(true);
  const a1 = { name: 'user/ro-storage', width: 2, height: 2, frames: [] };
  globalThis.localStorage.setItem(LEGACY_KEY, JSON.stringify([a1]));

  const rows = await readShelf();
  assert.deepEqual(rows.map(r => r.name), ['user/ro-storage']);
});

test('oracle: keepDrawing rejects duplicate names with friendly ConstraintError message and deleteDrawing removes rows', async () => {
  env.reset();
  const art = { name: 'user/unique', width: 2, height: 2, frames: [] };
  await keepDrawing(art, 'content/parent-1');
  await assert.rejects(
    () => keepDrawing(art),
    { message: 'This name is already taken. Choose another name.' },
  );
  await deleteDrawing('user/unique');
  const rows = await readShelf();
  assert.deepEqual(rows, []);
});
