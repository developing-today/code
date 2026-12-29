import assert from "node:assert/strict";
import { assembleBundle } from "../graph/bundle.mjs";
import { digest } from "../graph/pack.mjs";
import { loadBootPack, serveBootPack } from "../graph/boot.mjs";
import { createBootCache } from "../graph/boot-cache.mjs";
import { resolveCachePolicy } from "../graph/cache-policy.mjs";
import { prepareBootRelease } from "../src/release-boot.mjs";
import { offlinePlan, offlineInstallation } from "../src/offline-install.mjs";
import { accountKey } from "./graph-boot-cache-fixture.mjs";
import { key, encode, file, setup } from "./release-fixture.mjs";

export async function fixture(t,owned, storage) {
  const f = await setup(t,"reviewed",true,owned);
  const { graph, host, status, wasm, publish, payload, query } = f;
  const keys = await key();
  const signer = { role:"publisher", actor:"release", issued:Date.now(), key:keys.privateKey };
  const trust = { role:signer.role, actor:signer.actor, key:keys.publicKey };
  const read = hash => [...graph.values()].find(row=>row.file.hash===hash)?.bytes;
  const authorize = () => "public";
  const boot = await prepareBootRelease({ host, signer, read, authorize, resolve:id=>graph.get(id)?.file,
    release:{ ...status.packet, bytes:wasm.bytes }, ...payload });
  const variant = boot.plan.variant;
  const binding = await publish(boot.manifest);
  const late = file("late.txt",encode("required after startup"),"text");
  const bundle = await assembleBundle({ signer, authorize, target:"web",
    items:[{ object:late.id, file:late.file, bytes:late.bytes }] });
  const plan = { variant, target:"web", hash:bundle.hash, wireBytes:bundle.bytes.length,
    rows:[{ object:late.id, file:late.file }] };
  const extra = { id:digest(encode(JSON.stringify(["id.boot/v1",plan]))), plan, bundle };
  const exact = { ...query,pin:{ binding:binding.id,target:boot.manifest.id } };
  const record = offlinePlan({ query:exact, variant, boot:boot.id, late:[extra.id] });
  const packs = new Map([[boot.id,boot],[extra.id,extra]]);
  const requests = [], objects = new Map(), secret = await accountKey();
  const state = { hold:false, allowed:true, account:"user", status:"current" };
  const policy = resolveCachePolicy({ user:{ label:"choice", settings:{ pin:true,allowStale:true,retainMs:60_000 } } });
  function cache(deviceBytes=1<<20,allowPin=()=>true,settings={}) {
    const selected = Object.keys(settings).length ? resolveCachePolicy({ user:{ label:"choice",
      settings:{ pin:true,allowStale:true,retainMs:60_000,...settings } } }) : policy;
    const disk = storage?.() ?? { objects, exclusive:(_,run)=>run() };
    return createBootCache({ owner:"user", upstream:"catalog", key:secret, objects:disk.objects, deviceBytes,
      account:()=>state.account, status:(id,signal)=>typeof state.status==="function" ? state.status(id,signal) : state.status, exclusive:disk.exclusive,
      policy:selected, expectedVersion:()=>selected.version, allowPin });
  }
  const pack = id => {
    const item = packs.get(id);
    return { ...item, variant, trust, authorize, request: ids => {
      requests.push(id);
      if (state.hold) throw Error("interrupted");
      return serveBootPack(ids,{ ...item, variant, trust, authorize, signer, read });
    } };
  };
  async function evictUnrelated() {
    const budget = boot.plan.rows.reduce((n,row)=>n+row.file.size,late.bytes.length+4);
    for (const text of ["xxxx","yyyy"]) {
      const item = file("other",encode(text));
      const bundle = await assembleBundle({ signer, authorize, target:"web",
        items:[{ object:item.id, file:item.file, bytes:item.bytes }] });
      const other = { ...variant, appId:"other" };
      const plan = { variant:other, target:"web", hash:bundle.hash, wireBytes:bundle.bytes.length,
        rows:[{ object:item.id, file:item.file }] };
      const id = digest(encode(JSON.stringify(["id.boot/v1",plan])));
      const server = { id, plan, variant:other, trust, authorize, bundle };
      const result = await loadBootPack({ ...server, cache:cache(budget), store:new Map(),
        request:ids=>serveBootPack(ids,server) });
      assert.equal(result.cache.evictions,text==="xxxx"?0:1);
    }
  }
  const install = (cacheHandle=cache(), changes) => offlineInstallation(record.id,{
    host, cache:cacheHandle, pack, lookup:()=>record, authorized:row=>state.allowed && row.id===record.id, ...changes,
  });
  status.allowed = false;
  // Only the private test server may assemble a signed subset.
  const serverPack = id => ({ ...pack(id), signer, read });
  return { ...f, binding, trust, cache, install, objects, state, record, boot, extra, late, requests, pack,
    serverPack, evictUnrelated };
}
