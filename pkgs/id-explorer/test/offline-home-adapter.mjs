// Browser-only test adapter for a trusted device bridge. The bridge
// returns account unlock and trust roots. The release history, plans,
// payloads and last-used choice all have to survive in the profile.
import { browserObjects } from "../player/graph-read.mjs";
import { resolveCachePolicy } from "../graph/cache-policy.mjs";
import { createBootCache } from "../graph/boot-cache.mjs";
import { offlineInstallation } from "../src/offline-install.mjs";
import { createBrotliDecoder } from "../graph/brotli-decoder.mjs";

export async function unlock({ signal,decodeBrotli,createWorker }) {
  const device = await globalThis.unlockTestDevice();
  const { owner } = device;
  const account = ()=>signal.aborted ? null : owner;
  const verify = raw=>crypto.subtle.importKey("raw",new Uint8Array(raw),"Ed25519",false,["verify"]);
  const key = await crypto.subtle.importKey("raw",new Uint8Array(device.secret),"AES-GCM",false,["encrypt","decrypt"]);
  const authority = await verify(device.authority), issuer = await verify(device.issuer);
  const policy = resolveCachePolicy({ user:{ label:"explicit",settings:{ pin:true,allowStale:true } } });
  const cache = createBootCache({ owner,account,policy,key,objects:browserObjects(),deviceBytes:4<<20,
    upstream:"catalog",signal,allowPin:()=>true,status:()=>globalThis.testAuthorityStatus(),
    requireFresh:()=>device.fresh,expectedVersion:()=>policy.version });
  return {
    owner,signal,account,cache,authorized:plan=>account()===owner && plan.id===device.approved,
    pack:()=>({ decodeBrotli,authorize:()=>"public",trust:{ actor:"release",role:"publisher",key:issuer } }),
    host:{
      authority,home:device.home,releaseSignal:signal,ceiling:()=>"public",status:()=>"active",
      current:()=>account()===owner,catalog:{ published:()=>account()===owner,watchPublication:()=>()=>{} },
      budget:{ timeMs:15000,source:"cold-test" },createWorker,
    },
  };
}

// Used only on the separate online preparation page. This is tree-shaken
// out of the shell adapter. No URL ever provides this after shutdown.
export async function acquire(data) {
  const decodeBrotli = await createBrotliDecoder(new Uint8Array(await
    (await fetch("/private-offline/decoder.wasm")).arrayBuffer()),data.pin);
  const controller = new AbortController();
  const runtime = await unlock({ signal:controller.signal,decodeBrotli });
  const { record,manifest,plans } = data;
  const install = await offlineInstallation(record.id,{ ...runtime,keepHistory:true,
    lookup:()=>({ ...record,title:"Checklist" }),
    host:{ ...runtime.host,resolve:()=>data.binding,
      admission:()=>({ record:data.signed,signature:new Uint8Array(data.signature) }),
      read:id=>id===manifest.id ? { file:manifest.file,bytes:new Uint8Array(manifest.bytes) }:null,
    },
    pack:id=>{
      const part = [record.boot,...record.late].indexOf(id);
      return { ...runtime.pack(id),plan:plans[part],request(ids,signal) {
        const url = new URL("/pack",location.href);
        url.searchParams.set("part",part);
        for (const key of ids) url.searchParams.append("id",key);
        return fetch(url,{ signal,credentials:"omit",redirect:"error" });
      } };
    },
  });
  await install.advance();
  await install.advance();
  const checked = await install.open({ remember:true });
  checked.release.disconnect();
  controller.abort();
}
