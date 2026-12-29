// Private host orchestration over signed names and verified boot plans.
// The host independently certifies the complete minimum dependency list.
// Observing the first boot is never evidence that this list is complete.
import { keepOfflineHistory, readOfflineHistory } from "./offline-history.mjs";
import { loadBootPack } from "../graph/boot.mjs";
import { assertBootCacheAccess, forgetBootInstall, lastBootInstall, previewBootPins, previewBootSet } from "../graph/boot-cache.mjs";
import { digest } from "../graph/pack.mjs";
import { graphId, requireRead as check } from "../graph/read-pull.mjs";
import { releaseQuery, resolveRelease } from "./named-release.mjs";
import { bootReader } from "./release-boot.mjs";

const hash = value => digest(new TextEncoder().encode(JSON.stringify(value)));
const hex = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const slot = ({ namespace,name }) => hash(["id.offline-slot/v1",namespace,name]);

// Build a deterministic lookup key for a trusted catalog record. Neither
// the key nor a locally stored record signs or approves the dependencies.
export function offlinePlan({ query, variant, boot, late }) {
  const exact = releaseQuery(query);
  check(exact.pin && exact.version !== null && graphId(boot) && Array.isArray(late) &&
    late.length < 64 && [...late].every(graphId) && new Set([boot,...late]).size===late.length+1,"offline-plan");
  const { appId, buildSha256, variantHash } = variant;
  check(typeof appId === "string" && /^[A-Za-z0-9._-]{1,128}$/.test(appId) &&
    hex(buildSha256) && hex(variantHash),"offline-plan");
  const body = { query:exact, variant:Object.freeze({ appId, buildSha256, variantHash }),
    boot, late:Object.freeze([...late].sort()) };
  return Object.freeze({ ...body, id:hash(["id.offline-plan/v1",body]) });
}

export async function lastInstallation(cache, query) {
  return lastBootInstall(cache,slot(releaseQuery(query)));
}

export function removeInstallation(cache, record) {
  const plan = offlinePlan(record);
  check(plan.id===record.id,"offline-plan");
  return forgetBootInstall(cache,slot(plan.query),plan.id);
}

const inspected = new WeakMap();

export async function offlineInstallation(id, { cache, lookup, authorized, pack, host, signal,
  forInstallation, history=false, keepHistory=false }) {
  assertBootCacheAccess(cache);
  signal?.throwIfAborted();
  check(graphId(id),"offline-plan");
  const input = await lookup(id,signal);
  const plan = offlinePlan(input);
  const title = typeof input.title==="string" ? input.title.slice(0,160) : plan.variant.appId;
  check(plan.id===id,"offline-plan");
  const required = [plan.boot,...plan.late];
  function active() {
    signal?.throwIfAborted();
    assertBootCacheAccess(cache);
    check(authorized(plan)===true,"offline-denied");
  }
  active();
  // Shared pack IDs do not identify an approved release. Bind both the
  // name resolver and transfer authority to this exact installation.
  if (forInstallation) ({ host,pack } = forInstallation(id));
  if (history) {
    check(!keepHistory,"offline-plan");
    ({ host,pack } = await readOfflineHistory(cache,id,host,pack));
    active();
  }

  // Every access re-resolves the trusted plan and its clearance. The
  // account, policy, variant and requested member set cannot come from
  // transport input. No request or unscoped local read on offline opens.
  async function options(key, cacheIntent, offline, actionSignal=signal) {
    active();
    const source = await pack(key,actionSignal);
    active();
    check(source?.plan?.rows?.length>0,"offline-plan");
    const authorize = async (row,scope) => {
      active();
      const result = await source.authorize(row,scope);
      active();
      return result;
    };
    return { id:key, plan:structuredClone(source.plan), scope:source.scope, trust:source.trust,
      request:offline ? undefined : source.request, authorize, budget:source.budget,
      decodeBrotli:source.decodeBrotli, variant:plan.variant, cache, cacheIntent,
      offline, installation:id, bootCount:key===plan.boot ? required.length : undefined,
      store:new Map(), signal:actionSignal };
  }

  async function revalidate() {
    let stale = false, failure;
    const priority = ["not-held","unavailable","absent","revoked"];
    for (const key of required) {
      try {
        const result = await loadBootPack(await options(key,"revalidate",true));
        if (result.revalidation==="stale") stale = true;
      } catch (error) {
        // A temporary miss for one member cannot conceal the authority's
        // negative for a different required member.
        const rank = priority.indexOf(error?.code);
        if (rank<0) throw error;
        if (rank>priority.indexOf(failure?.code)) failure = error;
      }
      active();
    }
    if (failure) throw failure;
    return Object.freeze({ stale });
  }

  async function inspect() {
    const summaries = [];
    for (const key of required)
      summaries.push(await loadBootPack(await options(key,"inspect",true)));
    const costs = await previewBootPins(cache,summaries);
    active();
    const incomplete = summaries.map(row=>!row.attached || row.state!=="pinned");
    const missingLate = plan.late.filter((_,i)=>incomplete[i+1]);
    const next = incomplete.indexOf(true);
    const state = costs.quotaConflict ? "storage-pressure" : next===0 ? "missing-boot" :
      next>0 ? "missing-late" : "pinned";
    const result = Object.freeze({ ...costs, state, next, required:required.length,
      completed:incomplete.filter(value=>!value).length, missingLate:Object.freeze(missingLate),
      lost:summaries.some(row=>row.attached && row.missing>0),
      stale:summaries.some(row=>row.revalidation==="stale") });
    inspected.set(result,{ summaries,plan,title });
    return result;
  }

  // One durable signed plan per step. Pause by not calling again, or
  // abort a transfer via signal. Resume by inspecting the same exact ID.
  async function advance() {
    const progress = await inspect();
    check(!progress.quotaConflict,"cache-quota");
    if (progress.next<0) return progress;
    const key = required[progress.next];
    await loadBootPack(await options(key,"install",false));
    active();
    return inspect();
  }

  async function open({ remember=false }={}) {
    const progress = await inspect();
    check(progress.state==="pinned","offline-incomplete");
    let opened = false;
    const openBoot = bootReader(async (key,live) => {
      check(key===plan.boot,"offline-plan");
      const input = await options(key,"open",true,live);
      opened = true;
      return input;
    });
    const signals = [signal,host.signal].filter(Boolean);
    const release = await resolveRelease(plan.query,{ ...host, openBoot, signal:AbortSignal.any(signals),
      read(key) {
        active();
        // A manifest that lost its boot binding cannot fall back to
        // fetching executable bytes through the ordinary media reader.
        check(key===plan.query.pin.target || opened,"offline-plan");
        return host.read(key);
      },
    });
    try {
      active();
      check(opened && release.current() && release.binding===plan.query.pin.binding &&
        release.manifest===plan.query.pin.target && release.app===plan.variant.appId &&
        release.buildSha256===plan.variant.buildSha256,"offline-plan");
      const confirmed = await inspect();
      check(confirmed.state==="pinned","offline-incomplete");
      if (keepHistory && !progress.stale && !confirmed.stale)
        await keepOfflineHistory({ cache,plan,title,host,pack,signal,active,release });
      if (remember) await lastBootInstall(cache,slot(plan.query),id);
      active();
      check(release.current(),"offline-denied");
      return Object.freeze({ release, state:"ready", stale:progress.stale || confirmed.stale,
        async readLate(key,object) {
          active();
          check(release.current() && plan.late.includes(key) && graphId(object),"offline-denied");
          const input = await options(key,"open",true,release.signal);
          await loadBootPack(input);
          active();
          const item = input.store.get(object);
          const bytes = input.store.get(item?.file?.hash);
          check(release.current() && input.plan.rows.some(row=>row.object===object) &&
            bytes instanceof Uint8Array && digest(bytes)===item.file.hash,"offline-denied");
          return { file:structuredClone(item.file), bytes:new Uint8Array(bytes) };
        },
      });
    } catch (error) {
      release.disconnect();
      throw error;
    }
  }

  return Object.freeze({ inspect, advance, open, revalidate });
}

const reviews = new WeakMap();
const kinds = new Set(["recommended","popular","complete"]);

// A set comes from an authenticated catalog snapshot, never from visible
// cards, a search window or a guest. Refuse an incomplete or oversized
// scope rather than silently truncating a selection that says "complete".
export async function previewOfflineSet(kind, runtime) {
  const { cache, signal, selection, setLimit, authorized } = runtime;
  assertBootCacheAccess(cache);
  signal?.throwIfAborted();
  check(kinds.has(kind) && typeof selection==="function" && Number.isSafeInteger(setLimit) && setLimit>0,
    "offline-set");
  const selected = await selection(kind,signal);
  signal?.throwIfAborted();
  check(selected && selected.kind===kind && typeof selected.scope==="string" &&
    selected.scope.trim() && selected.scope.length<=160 && Array.isArray(selected.ids) &&
    selected.ids.length===selected.count && selected.count>0,"offline-set");
  check(selected.count<=setLimit,"offline-set-limit");
  const { scope } = selected;
  const ids = [...selected.ids];
  check(ids.every(graphId) && new Set(ids).size===ids.length,"offline-set");
  const groups = [], members = [], records = [];
  let required = 0, completed = 0, separateBytes = 0;
  for (const id of ids) {
    signal?.throwIfAborted();
    const install = await offlineInstallation(id,runtime);
    const row = await install.inspect();
    const { summaries, plan, title } = inspected.get(row);
    groups.push(summaries);
    records.push(plan);
    members.push(Object.freeze({ title,app:plan.variant.appId,version:plan.query.version,
      build:plan.variant.buildSha256,requiredBytes:row.requiredBytes,missingBytes:row.missingBytes,
      required:row.required,completed:row.completed }));
    separateBytes += row.requiredBytes;
    required += row.required;
    completed += row.completed;
    check(Number.isSafeInteger(separateBytes),"cache-quota");
  }
  const costs = await previewBootSet(cache,groups);
  signal?.throwIfAborted();
  assertBootCacheAccess(cache);
  check(records.every(plan=>authorized(plan)===true),"offline-denied");
  const review = Object.freeze({ ...costs, kind, scope, count:ids.length,
    sharedBytes:separateBytes-costs.requiredBytes, required, completed, members:Object.freeze(members) });
  reviews.set(review,{ cache, ids });
  return review;
}

// Re-review immediately before acquiring anything. An opaque review is
// bound to the active cache and exact membership. It grants no permission.
// Every step still verifies the release, policy and plan before transfer.
export async function acquireOfflineSet(review, runtime, progress) {
  const prior = reviews.get(review);
  check(prior && prior.cache===runtime.cache,"offline-set");
  async function confirm() {
    const current = await previewOfflineSet(review.kind,runtime);
    const { ids } = reviews.get(current);
    check(current.scope===review.scope && current.policyVersion===review.policyVersion &&
      current.count===review.count && ids.every((id,i)=>id===prior.ids[i]) &&
      current.requiredBytes===review.requiredBytes && current.missingBytes<=review.missingBytes,"offline-set-changed");
    check(!current.quotaConflict,"cache-quota");
    check(!current.metadataConflict,"cache-metadata");
    check(!current.pinConflict,"pin-refused");
    return current;
  }
  const initial = await confirm();
  let completed = initial.completed;
  for (const [i,id] of prior.ids.entries()) {
    const install = await offlineInstallation(id,runtime);
    let row = await install.inspect();
    check(row.completed>=initial.members[i].completed && row.missingBytes<=initial.members[i].missingBytes,
      "offline-set-changed");
    completed += row.completed-initial.members[i].completed;
    while (row.completed<row.required) {
      runtime.signal?.throwIfAborted();
      const next = await install.advance();
      check(next.completed>row.completed,"offline-incomplete");
      completed += next.completed-row.completed;
      row = next;
      progress?.({ completed,required:review.required });
    }
    if (runtime.keepHistory) (await install.open()).release.disconnect();
  }
  const final = await confirm();
  check(final.completed===final.required,"offline-incomplete");
  return final;
}
