// Only explicit public subscriptions live here. Account state, previews of
// quoted posts, and arbitrary fields from the timeline never enter the cache.
import { graphId, normalizeCategory, normalizeTarget } from "./discussion.mjs";

const PAGE = 8, MAX_TOPICS = 8, MAX_ITEMS = 32, MAX_BYTES = 3 << 20;
const utf8 = new TextEncoder();
const isId = value => typeof value === "string" && graphId.test(value);
const fields = ["room", "target", "category", "thread", "images"];
const invalid = () => { throw new Error("Invalid public topic."); };

function topic(value) {
  if (!value || typeof value !== "object" || Array.isArray(value) ||
      Object.keys(value).some(k => !fields.includes(k))) invalid();
  const {room, target, category, thread, images = false} = value;
  if (typeof room !== "string" || !/^[a-z0-9][a-z0-9_-]{0,47}$/.test(room) ||
      room === "connections" || typeof images !== "boolean") invalid();
  const scope = {room};
  if (target != null) {
    if (room !== "links") invalid();
    scope.target = normalizeTarget(target);
  }
  if (category != null) scope.category = normalizeCategory(category);
  if (thread != null) {
    if (!isId(thread)) invalid();
    scope.thread = thread;
  }
  if (room === "links" && !scope.target && !scope.thread && !scope.category) invalid();
  return {...scope, images};
}

// Image retention is a preference on a subscription, never an API filter.
function key({room, target, category, thread}) {
  return JSON.stringify([room, target, category, thread]);
}

function database() {
  let opening;
  const unavailable = () => new Error("Browser storage unavailable. Allow site storage to save topics.");
  function open() {
    return opening ??= new Promise((resolve, reject) => {
      const request = indexedDB.open("id-public-topics-v1", 1);
      request.onupgradeneeded = () => {
        request.result.createObjectStore("topics");
        request.result.createObjectStore("pages");
      };
      request.onerror = () => reject(unavailable());
      request.onsuccess = () => {
        const db = request.result;
        db.onversionchange = () => { db.close(); opening = null; };
        resolve(db);
      };
    }).catch(() => { opening = null; throw unavailable(); });
  }

  // A narrow index avoids deserializing image bytes merely to poll the
  // subscription list. Both stores change in one read/write transaction.
  async function transact(mode, work) {
    const db = await open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(["topics","pages"], mode);
      let result;
      tx.oncomplete = () => resolve(result);
      tx.onabort = () => reject(tx.error?.name === "QuotaExceededError"
        ? new Error("Site storage is full. Remove a saved topic and try again.") : unavailable());
      function receive(request, use = x => x) {
        request.onsuccess = () => {
          try { result = use(request.result); }
          catch (error) { tx.abort(); reject(error); }
        };
      }
      work(tx.objectStore("topics"), tx.objectStore("pages"), receive);
    });
  }
  return {
    list: () => transact("readonly", (index, _, receive) => receive(index.getAll())),
    read: id => transact("readonly", (_, pages, receive) => receive(pages.get(id))),
    clear: () => transact("readwrite", (index, pages) => { index.clear(); pages.clear(); }),
    update: (id, apply) => transact("readwrite", (index, pages, receive) => {
      const count = index.count();
      receive(pages.get(id), old => {
        const next = apply(old, count.result);
        if (next === undefined) return old;
        if (next === null) { index.delete(id); pages.delete(id); }
        else { index.put(next.scope, id); pages.put(next, id); }
        return next;
      });
    }),
  };
}

function check(ok) {
  if (!ok) throw new Error("Public topic response did not match the subscription.");
}

async function pageJSON(response) {
  if (!response.ok) throw new Error("Could not refresh this public topic.");
  const reader = response.body?.getReader();
  check(reader);
  const decoder = new TextDecoder("utf-8", {fatal:true});
  let json = "", size = 0;
  try {
    for (;;) {
      const {value, done} = await reader.read();
      if (done) return JSON.parse(json + decoder.decode());
      size += value.byteLength;
      check(size <= 256 * 1024);
      json += decoder.decode(value, {stream:true});
    }
  } finally { reader.cancel().catch(() => {}); }
}

function validatePage(scope, page, cursor) {
  const {room, target, category, thread} = scope;
  check(Array.isArray(page?.items) && page.items.length <= PAGE && page.viewer == null);
  const seen = new Set();
  function validate(item) {
    check(isId(item?.id) && !seen.has(item.id) && item.room === room &&
      Number.isSafeInteger(item.seq) && item.seq > 0 &&
      Number.isSafeInteger(item.created) && item.created >= 0 &&
      (!target || item.target === target) && (!category || item.category === category));
    seen.add(item.id);
    if (item.target != null) check(normalizeTarget(item.target) === item.target);
    if (item.category != null) check(normalizeCategory(item.category) === item.category);
    for (const name of ["replyTo","quote","image","action"]) {
      if (item[name] != null) check(isId(item[name]));
    }
  }
  if (thread) {
    validate(page.parent);
    check(page.parent.id === thread);
  } else check(page.parent == null);
  let last = cursor || Infinity;
  for (const item of page.items) {
    validate(item);
    check(cursor ? item.seq > last : item.seq < last);
    if (thread) check(item.replyTo === thread && item.seq > page.parent.seq);
    last = item.seq;
  }
  check(page.next == null || (page.items.length === PAGE && page.next === last));
}

function verifiedRow(event, post, images) {
  check(post?.id === event.id && post.object?.kind === "file" &&
    post.object.format === "text" && typeof post.text === "string" &&
    utf8.encode(post.text).length <= 32768);
  const {id, object, text, action, image, edges, refs} = post;
  const {seq, created, room} = event;
  const row = {id, object, text, edges, refs, seq, created, room};
  for (const name of ["target","category","replyTo","quote"]) {
    if (event[name] != null) row[name] = event[name];
  }
  if (event.action != null || action) {
    check(action?.id === event.action && action.value?.object === id);
    for (const name of ["room","target","category","replyTo","quote","image"])
      check((event[name] ?? null) === (action.value[name] ?? null));
    row.action = action;
  }
  if (event.image != null || image) {
    check(image?.id === event.image && image.object?.format === "bytes");
    row.image = {id:image.id, object:image.object};
    if (images) {
      check(image.bytes instanceof Uint8Array && image.bytes.length <= 512 * 1024);
      row.image.bytes = image.bytes;
    }
  }
  return row;
}

function retained(rows) {
  const items = [];
  let remaining = MAX_BYTES;
  for (const row of rows) {
    const {image, ...data} = row;
    if (image) data.image = {id:image.id, object:image.object};
    remaining -= utf8.encode(JSON.stringify(data)).length + (image?.bytes?.byteLength || 0);
    if (remaining < 0) {
      check(items.length > 0);
      break;
    }
    items.push(row);
    if (items.length === MAX_ITEMS) break;
  }
  return items;
}

const fresh = scope => ({scope, items:[], cursor:0, updated:0, more:false});
function snapshot(state) {
  if (!state) return null;
  const {scope, items, cursor, updated, more} = state;
  return {scope, items, cursor, updated, more};
}

export function createReplica({
  guard, signal, onChange = () => {}, store = database(), fetch:send = globalThis.fetch,
  pullObject = async (...args) => (await import("./objects.mjs")).pullObject(...args),
} = {}) {
  const jobs = new Map(), due = new Map();
  let stop;
  function allowed() {
    return !signal?.aborted && globalThis.navigator?.onLine !== false &&
      !globalThis.document?.hidden && guard?.() === true;
  }
  function cancel(id) {
    const job = jobs.get(id);
    if (job) { jobs.delete(id); job.controller.abort(); }
    due.delete(id);
  }
  function cancelAll() {
    for (const id of jobs.keys()) cancel(id);
    due.clear();
  }
  async function list() { return store.list(); }
  async function read(value) { return snapshot(await store.read(key(topic(value)))); }

  async function follow(value) {
    const scope = topic(value), id = key(scope);
    const saved = await store.update(id, (old, count) => {
      if (!old && count >= MAX_TOPICS) throw new Error("Remove a topic before following more than eight.");
      if (old?.scope.images === scope.images) return;
      cancel(id);
      const state = old || fresh(scope);
      if (!scope.images) for (const item of state.items) {
        if (item.image) delete item.image.bytes;
      }
      return {...state, scope, epoch:crypto.randomUUID()};
    });
    onChange(scope);
    return snapshot(saved);
  }

  async function unfollow(value) {
    const scope = topic(value), id = key(scope);
    cancel(id);
    await store.update(id, () => null);
    onChange(scope);
  }

  async function clear() {
    cancelAll();
    await store.clear();
    onChange(null);
  }

  async function refresh(state, controller) {
    const {scope, cursor, items} = state;
    const {images, ...filters} = scope;
    const params = new URLSearchParams({...filters, details:"1", limit:String(PAGE)});
    if (cursor) params.set("after", cursor);
    function active() { return !controller.signal.aborted && allowed(); }
    function requireActive() {
      if (!active()) throw new Error("Public topic refresh paused.");
    }
    requireActive();
    const page = await pageJSON(await send("/try/graph/api?" + params, {
      credentials:"omit", mode:"same-origin", redirect:"error", cache:"no-store",
      referrerPolicy:"no-referrer", signal:controller.signal,
    }));
    // Validate the entire page before resolving even one object. A cursor
    // advances only once every selected post has passed verification.
    validatePage(scope, page, cursor);
    const existing = new Map(items.map(item => [item.id, item]));
    const resolve = async event => {
      requireActive();
      const data = await pullObject(event.id, {signal:controller.signal, guard:active, images});
      return verifiedRow(event, data, images);
    };
    const incoming = [];
    if (page.parent) {
      const old = existing.get(page.parent.id);
      incoming.push(old && !(images && old.image && !old.image.bytes) ? old : await resolve(page.parent));
      existing.delete(page.parent.id);
    }
    for (const event of cursor ? [...page.items].reverse() : page.items) {
      incoming.push(await resolve(event));
      existing.delete(event.id);
    }
    // When a subscriber opts into images, backfill only still-retained
    // posts. Share the per-pass request bound with newly arriving posts.
    let budget = PAGE - page.items.length;
    for (const old of existing.values()) {
      if (!images || !budget) break;
      if (!old.image || old.image.bytes) continue;
      existing.set(old.id, await resolve({...old, action:old.action?.id, image:old.image.id}));
      budget--;
    }
    requireActive();
    return {...state, items:retained([...incoming, ...existing.values()]),
      cursor:Math.max(cursor, page.parent?.seq || 0, ...page.items.map(x => x.seq)),
      updated:Date.now(), more:!!cursor && page.next != null};
  }

  function request(value, preview) {
    const scope = topic(value), id = key(scope);
    const handle = preview ? "preview:" + JSON.stringify(scope) : id;
    if (jobs.has(handle)) return jobs.get(handle).work;
    const controller = new AbortController();
    const abort = () => controller.abort();
    signal?.addEventListener("abort", abort, {once:true});
    const timer = setTimeout(abort, 45000);
    const work = (async () => {
      const state = await (preview ? fresh(scope) : store.read(id));
      if (!state || jobs.get(handle)?.controller !== controller) return null;
      const next = await refresh(state, controller);
      if (preview) return snapshot(next);
      // Compare in the transaction: a second tab may already have advanced
      // the cursor, removed the scope, or followed it again with new options.
      const saved = await store.update(id, old => {
        if (!old || old.epoch !== state.epoch || old.cursor !== state.cursor) return;
        if (controller.signal.aborted || !allowed()) throw new Error("Public topic refresh paused.");
        return next;
      });
      if (saved?.epoch !== state.epoch) return null;
      due.set(id, {time:Date.now() + (saved.more ? 5000 : 60000), delay:0});
      onChange(saved.scope);
      return snapshot(saved);
    })().catch(error => {
      if (jobs.get(handle)?.controller !== controller) return null;
      if (!preview) {
        const delay = Math.min(600000, (due.get(id)?.delay || 30000) * 2);
        due.set(id, {time:Date.now() + delay, delay});
      }
      throw error;
    }).finally(() => {
      clearTimeout(timer);
      signal?.removeEventListener("abort", abort);
      if (jobs.get(handle)?.controller === controller) jobs.delete(handle);
    });
    jobs.set(handle, {work, controller});
    return work;
  }

  function start() {
    if (stop || signal?.aborted || !globalThis.document) return stop || (() => {});
    let timer, running = false, stopped = false;
    async function poll() {
      if (stopped || running || !allowed()) return;
      running = true;
      let wait = 30000;
      try {
        const scopes = await list();
        if (stopped || !allowed()) return;
        const next = scopes.map(s => [s, due.get(key(s))?.time || 0]).sort((a,b) => a[1] - b[1])[0];
        if (next && next[1] <= Date.now()) {
          wait = 5000;
          await request(next[0], false);
        } else if (next) wait = Math.min(wait, next[1] - Date.now());
      } catch { /* A previous verified snapshot stays readable during backoff. */ }
      finally {
        running = false;
        if (!stopped && allowed()) timer = setTimeout(poll, wait);
      }
    }
    function wake() {
      clearTimeout(timer);
      if (!running && allowed()) timer = setTimeout(poll, 0);
    }
    const events = [[document,"visibilitychange"], [window,"online"], [window,"pageshow"]];
    stop = () => {
      if (stopped) return;
      stopped = true;
      clearTimeout(timer);
      for (const [target, name] of events) target.removeEventListener(name, wake);
      signal?.removeEventListener("abort", stop);
      cancelAll();
      stop = null;
    };
    signal?.addEventListener("abort", stop, {once:true});
    for (const [target, name] of events) target.addEventListener(name, wake);
    wake();
    return stop;
  }
  return {list, read, follow, unfollow, clear, pull:async scope => request(scope,false),
    preview:async scope => request(scope,true), start};
}
