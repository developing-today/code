// Retention over the host's existing graph object adapter. The only index
// contains exact immutable plan identities. It never resolves a name, holds
// a replay or save, or grants access to the contents of a release.
import { digest } from "./pack.mjs";
import { graphId, natural, requireRead as check } from "./read-pull.mjs";
import { checkBundleSet } from "./bundle.mjs";
import { verifyCachePolicy } from "./cache-policy.mjs";

const encoder = new TextEncoder();
const encode = value => encoder.encode(JSON.stringify(value));
const keyOf = value => digest(encode(value)).slice(-64);
const indexBudget = 1 << 20;
const contexts = new WeakMap(), inspections = new WeakMap();
const scopeToken = value => typeof value === "string" && /^[A-Za-z0-9._:/-]{1,160}$/.test(value);

// Protect the index as well as the bytes. The trusted host provides an
// account key on each opening. Never persist that key in this object store.
export function createBootCache(host) {
  const { objects, owner, upstream, key, account, exclusive, deviceBytes } = host;
  check(scopeToken(owner) && scopeToken(upstream) && typeof account === "function" &&
    natural(deviceBytes) && typeof host.expectedVersion === "function" && typeof host.status === "function" &&
    typeof objects?.get === "function" && typeof objects.set === "function" &&
    typeof objects.delete === "function", "cache-host");
  check(key instanceof CryptoKey && !key.extractable && key.algorithm.name === "AES-GCM" &&
    key.algorithm.length === 256 && key.usages.includes("encrypt") && key.usages.includes("decrypt"), "cache-key");
  const prefix = "id.boot-cache/v1:" + keyOf([upstream,owner]) + ":";
  const lock = exclusive ?? globalThis.navigator?.locks?.request.bind(globalThis.navigator.locks);
  check(typeof lock === "function", "cache-lock");
  const handle = Object.freeze({});
  function active() {
    check(account() === owner && !host.signal?.aborted, "forbidden");
  }
  async function read(name, limit) {
    active();
    const value = await objects.get(name);
    active();
    if (value === undefined || value === null) return;
    check(value instanceof Uint8Array && value.length >= 28 && value.length <= limit + 28, "cache-corrupt");
    let clear;
    try {
      clear = await crypto.subtle.decrypt({ name:"AES-GCM", iv:value.slice(0,12),
        additionalData:encoder.encode(name) },key,value.slice(12));
    } catch { check(false,"cache-corrupt"); }
    active();
    return new Uint8Array(clear);
  }
  async function write(name, bytes) {
    active();
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const data = await crypto.subtle.encrypt({ name:"AES-GCM", iv,
      additionalData:encoder.encode(name) },key,bytes);
    const sealed = new Uint8Array(12 + data.byteLength);
    sealed.set(iv);
    sealed.set(new Uint8Array(data),12);
    active();
    await objects.set(name,sealed);
  }
  const name = prefix + "inventory";
  async function inventory() {
    const bytes = await read(name,indexBudget);
    return bytes ? JSON.parse(new TextDecoder("utf-8",{ fatal:true }).decode(bytes)) : [];
  }
  async function replace(rows) {
    const bytes = encode(rows);
    check(bytes.length <= indexBudget, "cache-metadata");
    await write(name,bytes);
  }
  async function discard(keys) {
    let pending = 0;
    for (const id of keys) {
      active();
      try { await objects.delete(prefix + id); } catch { pending++; }
    }
    return pending;
  }
  const selected = host.policy;
  const policy = () => verifyCachePolicy(selected,host.expectedVersion(),host.authority);
  const now = () => {
    const time = (host.now ?? Date.now)();
    check(natural(time),"clock");
    return time;
  };
  contexts.set(handle,{ host, active, policy, now, inventory, replace, discard, read, write, prefix,
    deviceBytes, run: operation => lock(prefix,operation) });
  return handle;
}

// A retained reader keeps its original account and policy guards even
// after the opening promise has returned to the release host.
export function assertBootCacheAccess(cache) {
  const ctx = contexts.get(cache);
  check(ctx,"cache-host");
  ctx.active();
  ctx.policy();
}

function files(rows) {
  const result = new Map();
  for (const row of rows) for (const [key,size] of row.items) result.set(key,size);
  return result;
}

function total(rows) {
  let sum = 0;
  for (const size of files(rows).values()) sum += size;
  check(natural(sum),"cache-quota");
  return sum;
}

function removed(old, rows) {
  const after = files(rows);
  return [...files(old).keys()].filter(key => !after.has(key));
}

function expired(row, now, settings) {
  return !row.pinned && (now < row.at || now - row.at >= Math.min(row.retainMs,settings.retainMs));
}

// Preflight and commit both run this decision. Never remove an unrelated
// pin or delete bytes before a new, complete inventory has committed.
function reserve(rows, entry, settings, deviceBytes) {
  let next = rows.filter(row => row.id !== entry.id &&
    (row.pinned || entry.at < row.at || entry.at - row.at < row.retainMs));
  next.sort((a,b) => a.at - b.at);
  for (const app of [true,false]) {
    const limit = app ? settings.appBytes : Math.min(deviceBytes,settings.userBytes ?? deviceBytes);
    if (limit === null) continue;
    const applies = row => !app || row.app === entry.app;
    const refs = new Map(), evicted = new Set();
    let used = 0;
    for (const row of [...next,entry]) {
      if (!applies(row)) continue;
      for (const [key,size] of row.items) {
        if (!refs.has(key)) used += size;
        refs.set(key,(refs.get(key) ?? 0) + 1);
      }
    }
    for (const row of next) {
      if (used <= limit) break;
      if (row.pinned || !applies(row)) continue;
      evicted.add(row);
      for (const [key,size] of row.items) {
        refs.set(key,refs.get(key)-1);
        if (!refs.get(key)) used -= size;
      }
    }
    check(used <= limit,"cache-quota");
    next = next.filter(row=>!evicted.has(row));
  }
  return [...next,entry];
}

function metadata(options) {
  check(graphId(options.id) && (options.scope === undefined || scopeToken(options.scope)), "cache-scope");
  // Never alias a public byte to an account, private object or name.
  const tier = options.scope === undefined ? ["public"] : ["scoped",options.scope];
  return { id:keyOf([tier,options.id]), byte:hash=>keyOf([tier,hash]) };
}

// A manual install and several independent release closures can share
// a plan. Removing one attachment cannot evict another one's exact pin.
function attachment(installation) {
  check(installation === undefined || graphId(installation),"cache-scope");
  return installation ?? "manual";
}
const attachments = row => row?.pins ?? (row?.pinned ? ["manual"] : []);

function detach(row,pin) {
  const next = { ...row,pins:attachments(row).filter(item=>item!==pin) };
  if (row.starts?.[pin]) {
    next.starts = { ...row.starts };
    delete next.starts[pin];
  }
  return next;
}

export async function removeBootCache(cache, options) {
  const ctx = contexts.get(cache);
  check(ctx,"cache-host");
  const { id } = metadata(options), pin = attachment(options.installation);
  return ctx.run(async () => {
    const rows = await ctx.inventory(), prior = rows.find(row=>row.id===id);
    if (!prior) return false;
    const pins = attachments(prior);
    if ((prior.pinned || options.installation !== undefined) && !pins.includes(pin)) return false;
    const next = rows.filter(row => row.id !== id);
    if (pins.length > 1) next.push(detach(prior,pin));
    await ctx.replace(next);
    check(await ctx.discard(removed(rows,next)) === 0,"cache-cleanup");
    return true;
  });
}

export async function manageBoot(options, plan, load) {
  const ctx = contexts.get(options.cache);
  check(ctx,"cache-host");
  const { active, host } = ctx;
  const intent = options.cacheIntent ?? "open";
  const revalidate = intent === "revalidate";
  const inspect = intent === "inspect" || revalidate;
  check(["open","install","inspect","revalidate","startup-prefetch","late-prefetch"].includes(intent),"cache-intent");
  check(inspect || (options.store instanceof Map && !options.store.size &&
    options.local === undefined),"cache-stage");
  const policy = ctx.policy(), { settings, version } = policy;
  const { id, byte } = metadata(options), pin = attachment(options.installation);
  const { appId, buildSha256, variantHash } = plan.variant;
  check(scopeToken(appId) && [buildSha256,variantHash].every(value =>
    typeof value === "string" && /^[a-f0-9]{64}$/.test(value)), "cache-scope");
  const app = keyOf(appId);
  const items = [...new Map(plan.rows.map(({file}) => [byte(file.hash),file.size]))];
  let status = "unchecked", evictions = 0, cleanupPending = 0;
  function notify(outcome, transfer) {
    try {
      Promise.resolve(host.observe?.(Object.freeze({ schema:"id.boot-cache-event/v1", version,
        intent, outcome, revalidation:status, evictions, cleanupPending, ...transfer }))).catch(()=>{});
    } catch {}
  }
  function requiresFresh() {
    const value = host.requireFresh === undefined ? false : host.requireFresh(options.id);
    check(typeof value === "boolean","forbidden");
    return value;
  }
  function current() {
    active();
    options.signal?.throwIfAborted();
    check(ctx.policy().version === version,"version");
    if (intent === "install") check(settings.pin && host.allowPin?.(options.id) === true,"pin-refused");
    if (status === "fresh" || status === "stale") check(!requiresFresh(),"unavailable");
  }
  const authorize = async (row, scope) => {
    active();
    const result = await options.authorize(row,scope);
    active();
    return result;
  };
  const config = { ...options, authorize };
  try {
    current();
    if (intent === "startup-prefetch") check(settings.startupPrefetch,"prefetch-refused");
    if (intent === "late-prefetch") check(settings.latePrefetch,"prefetch-refused");
    const before = await ctx.run(async () => {
      const rows = await ctx.inventory();
      return rows.find(row=>row.id===id);
    });
    const now = ctx.now();
    const freshnessRequired = requiresFresh();
    const usable = before && !before.denied && before.version === version &&
      !expired(before,now,settings) && now >= before.checkedAt && !freshnessRequired;
    // An installation-specific decision cannot be reused by another
    // attachment to the same public pack. Its host retains the negative.
    const individual = host.statusByInstallation===true;
    if (!individual && !revalidate && usable && now - before.checkedAt < settings.revalidateMs) status = "fresh";
    else {
      // Only the trusted authority supplies a definitive result. Neither
      // a transport exception nor a peer miss can clear an earlier denial.
      const answer = await host.status(options.id, options.signal, options.installation);
      current();
      check(["current","absent","revoked","unavailable","not-held"].includes(answer),"cache-status");
      status = answer;
      if (status === "absent" || status === "revoked") {
        if (individual) check(false,status);
        await ctx.run(async () => {
          const rows = await ctx.inventory();
          current();
          const row = rows.find(row=>row.id===id);
          if (row) { row.denied = true; await ctx.replace(rows); }
        });
        check(false,status);
      }
      if (status !== "current") {
        check(status === "unavailable" && usable && settings.allowStale, status);
        status = "stale";
      }
    }
    if (revalidate) {
      // Status only. No payload reads, promotion, admission or transfer.
      // A peer miss never becomes a denial. Only an authoritative
      // absence or withdrawal updates the retained negative above.
      current();
      notify(status);
      return Object.freeze({ revalidation:status });
    }
    if (!inspect && before?.pinned) check(policy.ceilings.pin?.value !== false,"pin-refused");
    const pins = [...attachments(before)];
    if (!inspect && options.offline===true && options.installation!==undefined)
      check(pins.includes(pin),"offline-incomplete");
    if (intent === "install" && !pins.includes(pin)) pins.push(pin);
    const entry = { id, app, items, pins, pinned:pins.length>0,
      at:now, retainMs:settings.retainMs, checkedAt:status === "current" ? now : before.checkedAt,
      version, denied:false };
    // Only the boot attachment needs an expected count and attempt ID.
    // Neither can be reconstructed from a missing catalog or a pack hash.
    if (before?.starts) entry.starts = before.starts;
    if ((intent==="install" || inspect) && options.bootCount>1 && !entry.starts?.[pin]) {
      check(graphId(pin) && natural(options.bootCount) && options.bootCount<=64,"cache-scope");
      entry.starts = { ...entry.starts,[pin]:{ count:options.bootCount,attempt:crypto.randomUUID() } };
    }
    const keep = entry.pinned || settings.retainMs > 0;
    const staging = new Map();
    let missing = 0;
    const verified = new Set();
    const summary = await ctx.run(async () => {
      current();
      const rows = await ctx.inventory(), prior = rows.find(row=>row.id===id);
      check(!prior?.denied || status === "current","revoked");
      check(JSON.stringify(prior) === JSON.stringify(before),"conflict");
      let quotaConflict = false;
      if (keep || inspect) {
        try { reserve(rows,entry,settings,ctx.deviceBytes); }
        catch (error) {
          if (!inspect || error.code !== "cache-quota") throw error;
          quotaConflict = true;
        }
      }
      const resident = files(rows.filter(row=>!row.denied && !expired(row,now,settings)));
      for (const {file} of plan.rows) {
        const key = byte(file.hash);
        const value = resident.has(key) ? await ctx.read(ctx.prefix+key,file.size) : null;
        if (value && value.length === file.size && digest(value) === file.hash) {
          staging.set(file.hash,value);
          verified.add(key);
        } else missing++;
      }
      const state = prior && expired(prior,now,settings) ? "expired" :
        missing ? (prior ? "incomplete" : "missing") : prior?.pinned ? "pinned" : "cached";
      return { state, missing, pinned:!!prior?.pinned, attached:attachments(prior).includes(pin),
        policyVersion:version, revalidation:status,
        requiredBytes:total([entry]), userBytes:total(rows), appBytes:total(rows.filter(row=>row.app===app)),
        quotaConflict, pinConflict:!!prior?.pinned && (!settings.pin || quotaConflict) };
    });
    if (inspect) {
      await checkBundleSet(plan.rows,config);
      current();
      notify(summary.state);
      inspections.set(summary,{ ctx, entry, verified, pin, id:options.id });
      return Object.freeze(summary);
    }
    if (status === "stale" || options.offline === true) check(!missing,"missing");
    const result = await load({ ...config, store:staging });
    await checkBundleSet(plan.rows,config);
    current();
    if (keep) await ctx.run(async () => {
      current();
      const rows = await ctx.inventory(), prior = rows.find(row=>row.id===id);
      check(!prior?.denied || status === "current","revoked");
      check(JSON.stringify(prior) === JSON.stringify(before),"conflict");
      const next = reserve(rows,entry,settings,ctx.deviceBytes);
      const created = [], previous = files(rows);
      try {
        for (const { file } of plan.rows) {
          const value = staging.get(file.hash), key = byte(file.hash);
          check(value instanceof Uint8Array && value.length === file.size && digest(value) === file.hash,"content");
          if (verified.has(key) && previous.has(key)) continue;
          if (!previous.has(key)) created.push(key);
          await ctx.write(ctx.prefix+key,value);
          const saved = await ctx.read(ctx.prefix+key,file.size);
          check(saved && saved.length === value.length && digest(saved) === file.hash,"storage-pressure");
          verified.add(key);
          previous.set(key,file.size);
        }
        await checkBundleSet(plan.rows,config);
        current();
        await ctx.replace(next);
      } catch (error) {
        await ctx.discard(created);
        if (error.name === "QuotaExceededError") check(false,"storage-pressure");
        throw error;
      }
      evictions = rows.length + Number(!prior) - next.length;
      cleanupPending = await ctx.discard(removed(rows,next));
    });
    current();
    check(!options.store.size,"cache-stage");
    for (const [key,value] of staging) options.store.set(key,value);
    const outcome = entry.pinned ? "pinned" : keep ? "cached" : "temporary";
    notify(outcome,result.transfer);
    return { ...result, cache:{ state:outcome, policyVersion:version, revalidation:status, evictions,
      cleanupPending, pinConflict:entry.pinned && !settings.pin } };
  } catch (error) {
    const reasons = ["pin-refused","prefetch-refused","cache-quota","cache-corrupt","cache-metadata",
      "storage-pressure","missing","revoked","unavailable","not-held","absent","forbidden","conflict"];
    notify(reasons.includes(error.code) ? error.code : "failed");
    throw error;
  }
}

// The opaque inspected values bind the exact scopes, sizes and verified
// holdings. Simulate all pins together before transferring the first body.
// Each release remains bounded to its own minimum closure. The host
// separately bounds how many exact releases its selection can contain.
export async function previewBootPins(cache, summaries) {
  return previewBootSet(cache,[summaries]);
}

export async function previewBootSet(cache, groups) {
  const ctx = contexts.get(cache);
  check(ctx && Array.isArray(groups) && groups.length,"cache-scope");
  ctx.active();
  const entries = [], held = new Set(), sizes = new Map();
  const { settings, version } = ctx.policy();
  let pinConflict = false;
  for (const summaries of groups) {
    check(Array.isArray(summaries) && summaries.length && summaries.length<=64,"cache-scope");
    for (const summary of summaries) {
      const proof = inspections.get(summary);
      check(proof?.ctx===ctx && proof.entry.version===version,"cache-scope");
      entries.push(proof);
      for (const [key,size] of proof.entry.items) {
        check(!sizes.has(key) || sizes.get(key)===size,"cache-scope");
        sizes.set(key,size);
      }
      for (const key of proof.verified) held.add(key);
      if (summary.pinConflict || ((!summary.attached || summary.missing) &&
          (!settings.pin || ctx.host.allowPin?.(proof.id)!==true))) pinConflict = true;
    }
  }
  return ctx.run(async () => {
    let rows = await ctx.inventory(), quotaConflict = false;
    try {
      for (const { entry,pin } of entries) {
        const prior = rows.find(row=>row.id===entry.id);
        const pins = [...new Set([...attachments(prior),pin])];
        const candidate = { ...entry,pinned:true,pins };
        if (prior?.starts) candidate.starts = { ...prior.starts,...entry.starts };
        rows = reserve(rows,candidate,settings,ctx.deviceBytes);
      }
    } catch (error) {
      if (error.code!=="cache-quota") throw error;
      quotaConflict = true;
    }
    let missingBytes = 0;
    for (const [key,size] of sizes) if (!held.has(key)) missingBytes+=size;
    ctx.active();
    check(ctx.policy().version===version,"version");
    return { requiredBytes:total(entries.map(proof=>proof.entry)), missingBytes,
      quotaConflict, policyVersion:version, pinConflict, metadataConflict:encode(rows).length>indexBudget };
  });
}

// Only opaque immutable closure IDs go in this encrypted bookmark. A
// bookmark is never accepted as a name authorization or an executable.
export async function lastBootInstall(cache, slot, update) {
  const ctx = contexts.get(cache);
  check(ctx && graphId(slot) && (update === undefined || graphId(update)),"cache-scope");
  return ctx.run(async () => {
    const name = ctx.prefix + "last:" + keyOf(slot);
    if (update !== undefined) await ctx.write(name,encoder.encode(update));
    const saved = await ctx.read(name,128);
    if (!saved) return null;
    const id = new TextDecoder().decode(saved);
    check(graphId(id) && (update===undefined || id===update),"cache-corrupt");
    return id;
  });
}

// The account can remove an entire install even after the host retracts
// it. Other closures and manual pins referencing the same plan survive.
export async function forgetBootInstall(cache, slot, installation) {
  const ctx = contexts.get(cache);
  check(ctx && graphId(slot) && graphId(installation),"cache-scope");
  return ctx.run(async () => {
    const rows = await ctx.inventory(), next = [];
    for (const row of rows) {
      const pins = attachments(row);
      if (!pins.includes(installation)) next.push(row);
      else if (pins.length>1) next.push(detach(row,installation));
    }
    await ctx.replace(next);
    const last = "last:" + keyOf(slot);
    const saved = await ctx.read(ctx.prefix+last,128);
    const keys = removed(rows,next);
    if (saved && new TextDecoder().decode(saved)===installation) keys.push(last);
    let cleanupPending = await ctx.discard(keys);
    try {
      const records = await history(ctx);
      if (Object.hasOwn(records,installation)) {
        delete records[installation];
        if (Object.keys(records).length) await ctx.write(ctx.prefix+"catalog",encode(records));
        else cleanupPending+=await ctx.discard(["catalog"]);
      }
    } catch { cleanupPending++; }
    ctx.active();
    return { removed:rows.length-next.length, cleanupPending };
  });
}

// Review only a provably incomplete attempt. A missing history alone
// cannot distinguish a paused download from a complete legacy copy.
export async function reviewPartialInstall(cache,installation,signal) {
  const ctx = contexts.get(cache);
  check(ctx && graphId(installation),"cache-scope");
  async function inspect() {
    assertBootCacheAccess(cache);
    signal?.throwIfAborted();
    const rows = await ctx.inventory();
    const attached = rows.filter(row=>attachments(row).includes(installation));
    const start = attached.find(row=>row.starts?.[installation])?.starts[installation];
    if (!natural(start?.count) || start.count>64 || attached.length>=start.count ||
        typeof start.attempt!=="string" || Object.hasOwn(await history(ctx),installation)) return null;
    return { rows,attempt:start.attempt,packs:keyOf(attached.map(row=>row.id).sort()) };
  }
  const review = await ctx.run(inspect);
  if (!review) return null;
  return Object.freeze({ async remove() {
    return ctx.run(async()=>{
      const current = await inspect();
      check(current && current.attempt===review.attempt && current.packs===review.packs,"conflict");
      const next = current.rows.flatMap(row=>{
        const pins = attachments(row);
        if (!pins.includes(installation)) return [row];
        return pins.length>1 ? [detach(row,installation)] : [];
      });
      signal?.throwIfAborted();
      await ctx.replace(next);
      return { cleanupPending:await ctx.discard(removed(current.rows,next)) };
    });
  } });
}

// Discover only opaque offline attachment IDs. The host separately
// authorizes each catalog record before showing its title or controls.
export async function installedBootIds(cache) {
  const ctx = contexts.get(cache);
  check(ctx,"cache-host");
  return ctx.run(async () => {
    const rows = await ctx.inventory();
    ctx.active();
    return [...new Set(rows.flatMap(attachments).filter(graphId))];
  });
}

// A separate, bounded and encrypted catalog. This holds only the
// evidence needed for exact signed reopens, never a host key or a save.
async function history(ctx) {
  const bytes = await ctx.read(ctx.prefix+"catalog",indexBudget);
  return bytes ? JSON.parse(new TextDecoder("utf-8",{ fatal:true }).decode(bytes)) : {};
}
export async function bootHistory(cache,installation,update) {
  const ctx = contexts.get(cache);
  check(ctx && graphId(installation),"cache-scope");
  return ctx.run(async ()=>{
    assertBootCacheAccess(cache);
    const rows = await ctx.inventory();
    check(rows.some(row=>attachments(row).includes(installation)),"offline-incomplete");
    const records = await history(ctx);
    if (update!==undefined) {
      records[installation] = update;
      const bytes = encode(records);
      check(bytes.length<=indexBudget,"cache-metadata");
      assertBootCacheAccess(cache);
      try { await ctx.write(ctx.prefix+"catalog",bytes); }
      catch (error) {
        if (error.name==="QuotaExceededError") check(false,"storage-pressure");
        throw error;
      }
      const saved = await ctx.read(ctx.prefix+"catalog",indexBudget);
      check(saved && digest(saved)===digest(bytes),"storage-pressure");
    }
    assertBootCacheAccess(cache);
    return records[installation]??null;
  });
}
