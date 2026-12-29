// The same signed pack, policy, permission changes and assertions run
// over native SQLite and the browser's real IndexedDB graph adapter.
import { descriptor, digest } from "../graph/pack.mjs";
import { assembleBundle } from "../graph/bundle.mjs";
import { loadBootPack, serveBootPack } from "../graph/boot.mjs";
import { createBootCache, removeBootCache } from "../graph/boot-cache.mjs";
import { resolveCachePolicy } from "../graph/cache-policy.mjs";

function expect(value, message) {
  if (!value) throw Error(message);
}
async function refused(promise, reason) {
  try { await promise; }
  catch (error) {
    expect(error.code === reason, "expected " + reason + " got " + error);
    return;
  }
  throw Error("expected refusal " + reason);
}
const layer = settings => ({ settings, label:"settings-1" });
const preferences = {
  app:layer({ startupPrefetch:true, latePrefetch:true, retainMs:500, appBytes:24 }),
  host:layer({ startupPrefetch:false, pin:false, appBytes:4, userBytes:16 }),
  user:layer({ pin:true, appBytes:8, latePrefetch:false, allowStale:true }),
};
const settings = resolveCachePolicy(preferences);
export const accountKey = () => crypto.subtle.generateKey({ name:"AES-GCM", length:256 },false,["encrypt","decrypt"]);

async function fixture(id, text, appId, scope) {
  const bytes = new TextEncoder().encode(text);
  const file = { kind:"file", format:"bytes", label:"asset", hash:digest(bytes), size:bytes.length, sources:[] };
  const object = descriptor(file);
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign","verify"]);
  const trust = { role:"publisher", actor:"publisher", key:keys.publicKey };
  const signer = { ...trust, issued:12, key:keys.privateKey };
  const variant = { appId, buildSha256:id.repeat(64), variantHash:"d".repeat(64) };
  const authorize = () => scope ? "scoped" : "public";
  const bundle = await assembleBundle({ items:[{ object, file, bytes, compressed:true }],
    target:"web", signer, scope, authorize });
  const plan = { variant, target:"web", hash:bundle.hash, wireBytes:bundle.bytes.length, rows:[{ object,file }] };
  const pin = digest(new TextEncoder().encode(JSON.stringify(["id.boot/v1",plan])));
  const options = { id:pin, scope, authorize, plan, variant, trust };
  return { ...options, request: ids => serveBootPack(ids,{ ...options, bundle }) };
}

export async function scenario(reopen, exclusive) {
  const owner = "private-user", scope = "private-grant";
  let now = 20, account = owner, current = "current", force = false, requests = 0;
  const key = await accountKey(), events = [], keys = new Set();
  let disk = await reopen(), pressure = false, drop = false;
  const objects = {
    get: name => disk.get(name),
    set: (name,value) => {
      if (pressure && name.endsWith(":inventory")) throw new DOMException("full", "QuotaExceededError");
      if (drop && !name.endsWith(":inventory")) return;
      keys.add(name);
      return disk.set(name,value);
    },
    delete: name => disk.delete(name),
  };
  function make(changes) {
    return createBootCache({ owner, upstream:"catalog", objects, key, policy:settings,
      expectedVersion:()=>settings.version, account:()=>account, deviceBytes:12, exclusive,
      now:()=>now, status:()=>current, allowPin:()=>true, requireFresh:()=>force,
      observe:row=>events.push(row), ...changes });
  }
  let cache = make();
  const first = await fixture("1","1111","cards",scope);
  const second = await fixture("2","2222","cards",scope);
  const third = await fixture("3","3333","cards",scope);
  const large = await fixture("4","44444444","cards",scope);
  const matching = await fixture("5","1111","other",scope);
  const repeated = await fixture("6","1111","other");
  const newcomer = await fixture("7","7777","new",scope);
  const open = (pack, cacheIntent="open", overrides) => loadBootPack({
    ...pack, cache, cacheIntent, store:new Map(),
    request(ids) { requests++; return pack.request(ids); }, ...overrides,
  });
  const inspect = pack => open(pack,"inspect");
  await refused(open(first,"startup-prefetch"),"prefetch-refused");
  await refused(open(first,"late-prefetch"),"prefetch-refused");
  await refused(open(first,"install",{ cache:make({allowPin:()=>false}) }),"pin-refused");
  const preview = await inspect(first);
  expect(preview.requiredBytes===4 && preview.missing===1 && !requests,"unexpected download");
  const pin = await open(first,"install");
  expect(pin.transfer.requests===1 && pin.transfer.transferredBytes===first.plan.wireBytes &&
    pin.cache.state==="pinned","cold transfer");
  expect(keys.size===2,"expected inventory and one complete file");
  const body = [...keys].find(key=>!key.endsWith(":inventory"));
  // Out-of-band inspection and simulated media loss use the host lock too.
  const inspectDisk = run => exclusive ? exclusive(body.slice(0,body.lastIndexOf(":")+1), run) : run();
  const sealed = await inspectDisk(() => disk.get(body));
  expect(sealed.length===32 && !body.includes(owner) && !body.includes(scope),"plaintext at rest");
  for (const name of keys) expect(!name.includes(first.id),"leaked plan identifier");
  disk = await reopen();
  cache = make();
  current = "unavailable";
  const store = new Map();
  const warm = await open(first,"open",{ offline:true, store });
  expect(warm.transfer.cacheHits===1 && !warm.transfer.requests && !warm.transfer.transferredBytes &&
    warm.cache.revalidation==="stale" && requests===1,"failed permitted stale reuse");
  expect(new TextDecoder().decode(store.get(first.plan.rows[0].file.hash))==="1111","wrong file");
  await refused(open(first,"open",{ cache:make({ requireFresh:async()=>false }) }),"forbidden");
  await refused(open(first,"open",{ cache:make({ status:()=>{ force = true; return "unavailable"; } }) }),
    "unavailable");
  await refused(open(first),"unavailable");
  force = false;
  current = "not-held";
  await refused(open(first),"not-held");
  current = "current";
  await refused(open(first,"open",{ authorize:()=>false }),"forbidden");
  await refused(open(first,"open",{ variant:second.variant }),"release");
  await refused(open(first,"open",{ cache:make({key:await accountKey()}) }),"cache-corrupt");
  account = "second-account";
  await refused(open(first),"forbidden");
  await refused(removeBootCache(cache,first),"forbidden");
  await refused(open(first,"open",{ cache:make({ owner:account }),offline:true }),"missing");
  account = owner;
  expect((await inspect(first)).state==="pinned","lost pin");
  await refused(open(large,"install"),"cache-quota");
  expect(requests===1,"downloaded without authority or capacity");
  expect((await inspect(large)).quotaConflict,"hidden quota refusal");
  const noPins = resolveCachePolicy({ user:layer({ pin:false,userBytes:1 }) });
  const tightened = await open(first,"inspect",{ cache:make({ policy:noPins,expectedVersion:()=>noPins.version }) });
  expect(tightened.pinned && tightened.pinConflict && tightened.quotaConflict,"silently lost pin");
  const authority = { allowCeiling:()=>true };
  const restricted = resolveCachePolicy({ ...preferences,
    ceilings:{ pin:{ value:false, reason:"classification", label:"private" } } },authority);
  const constrained = { cache:make({ policy:restricted, authority, expectedVersion:()=>restricted.version }) };
  await refused(open(first,"open",constrained),"pin-refused");
  expect((await open(first,"inspect",constrained)).pinConflict,"hidden classification conflict");
  const prefetch = resolveCachePolicy({ app:layer({ startupPrefetch:true, latePrefetch:true, retainMs:500 }) });
  const prefetched = { cache:make({ policy:prefetch, expectedVersion:()=>prefetch.version }) };
  now++;
  expect((await open(second,"startup-prefetch",prefetched)).cache.state==="cached","startup");
  expect((await open(second,"late-prefetch",prefetched)).transfer.cacheHits===1,"late");
  now++;
  expect((await open(third)).cache.evictions===1,"expected app eviction");
  expect((await inspect(second)).missing===1 && (await inspect(first)).pinned,"wrong eviction");
  expect((await open(matching)).transfer.requests===0,"no same-clearance deduplication");
  expect((await open(repeated)).transfer.requests===1,"public/private collision");
  expect((await inspect(first)).userBytes===12,"wrong deduplicated usage");
  pressure = true;
  await refused(open(newcomer),"storage-pressure");
  pressure = false;
  expect((await inspect(newcomer)).missing===1 && (await inspect(third)).missing===0,"partial publish");
  expect((await open(newcomer)).cache.evictions>0 && (await inspect(first)).pinned,"wrong device eviction");
  now+=550;
  expect((await inspect(newcomer)).state==="expired","retention");
  current = "revoked";
  await refused(open(first),"revoked");
  current = "unavailable";
  disk = await reopen();
  cache = make();
  await refused(open(first),"unavailable");
  current = "current";
  await open(first,"install");
  current = "absent";
  await refused(open(first),"absent");
  current = "unavailable";
  await refused(open(first),"unavailable");
  current = "current";
  await open(first,"install");
  await inspectDisk(() => disk.delete(body));
  const broken = await inspect(first);
  expect(broken.pinned && broken.state==="incomplete","missing data looked ready");
  await refused(open(first,"open",{offline:true}),"missing");
  expect((await open(first)).transfer.requests===1,"missing repair");
  expect(await removeBootCache(cache,first),"remove");
  expect(!await removeBootCache(cache,first),"idempotent removal");
  expect(!(await inspect(first)).pinned && (await inspect(first)).missing===1,"stale pin");
  const guarded = new Map();
  await refused(open(first,"install",{ store:guarded, request: async ids => {
    const reply = await first.request(ids);
    account = "switched";
    return reply;
  } }),"forbidden");
  account = owner;
  expect(!guarded.size && (await inspect(first)).missing===1,"account changed during response");
  let permitted = true;
  await refused(open(first,"install",{ cache:make({allowPin:()=>permitted}), request: async ids => {
    const reply = await first.request(ids);
    permitted = false;
    return reply;
  } }),"pin-refused");
  expect((await inspect(first)).missing===1,"pin outlived permission");
  drop = true;
  await refused(open(first,"install"),"storage-pressure");
  drop = false;
  expect((await inspect(first)).missing===1,"missing body published");
  const short = resolveCachePolicy({ user:layer({ retainMs:30,revalidateMs:5 }) });
  const ttl = { cache:make({ policy:short, expectedVersion:()=>short.version }) };
  await open(first,"open",ttl);
  current = "unavailable";
  now+=4;
  expect((await open(first,"open",ttl)).cache.revalidation==="fresh","lost freshness");
  now++;
  await refused(open(first,"open",ttl),"unavailable");
  now-=10;
  await refused(open(first,"open",ttl),"unavailable");
  const log = JSON.stringify(events);
  for (const value of [owner,scope,first.id,"1111","cards",first.plan.rows[0].file.hash])
    expect(!log.includes(value),"private telemetry");
  expect(events.some(row=>row.revalidation==="stale" && row.cacheHits===1) &&
    events.some(row=>row.evictions) && events.some(row=>row.outcome==="cache-quota"),"missing outcomes");
  return { downloads:events.filter(row=>row.requests===1).length, cold:pin.transfer.requests,
    warm:warm.transfer.requests, events:events.length };
}
