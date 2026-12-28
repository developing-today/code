// Private host orchestration over signed names and verified boot plans.
// The host independently certifies the complete minimum dependency list.
// Observing the first boot is never evidence that this list is complete.
import { loadBootPack } from "../graph/boot.mjs";
import { assertBootCacheAccess, forgetBootInstall, lastBootInstall, previewBootPins } from "../graph/boot-cache.mjs";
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

export async function offlineInstallation(id, { cache, lookup, authorized, pack, host, signal }) {
  assertBootCacheAccess(cache);
  signal?.throwIfAborted();
  check(graphId(id),"offline-plan");
  const plan = offlinePlan(await lookup(id,signal));
  check(plan.id===id,"offline-plan");
  const required = [plan.boot,...plan.late];
  function active() {
    signal?.throwIfAborted();
    assertBootCacheAccess(cache);
    check(authorized(plan)===true,"offline-denied");
  }
  active();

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
      offline, installation:id, store:new Map(), signal:actionSignal };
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
    return Object.freeze({ ...costs, state, next, required:required.length,
      completed:incomplete.filter(value=>!value).length, missingLate:Object.freeze(missingLate),
      lost:summaries.some(row=>row.attached && row.missing>0),
      stale:summaries.some(row=>row.revalidation==="stale"),
      pinConflict:summaries.some(row=>row.pinConflict) });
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

  return Object.freeze({ inspect, advance, open });
}
