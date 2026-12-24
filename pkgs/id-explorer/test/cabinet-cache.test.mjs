import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { createHash, webcrypto } from "node:crypto";

const origin = "https://test.invalid";
const source = "/try/midway.download";
const name = "id-player-midway-v1";
const shell = "<script>document.title='Bricks'</script>";
const digest = data=>createHash("sha256").update(data).digest();

function fixture() {
  const listeners={}, entries=new Map(), calls=[];
  const state={body:shell,status:null};
  const self={location:new URL(origin+"/try/player/cabinet-sw.js"),addEventListener:(name,fn)=>listeners[name]=fn};
  const release={games:["bricks"],digest:Array.from(digest(shell)),
    script:digest("document.title='Bricks'").toString("base64")};
  const caches={
    open:async key=>{assert.equal(key,name);return {put:(path,resp)=>entries.set(path,resp)}},
    match:async (path,opts)=>{assert.equal(opts.cacheName,name);return entries.get(path)?.clone()},
  };
  async function fetch(request,options) {
    calls.push([request,options]);
    if(request===source) {
      return {status:200,type:"basic",arrayBuffer:async()=>new TextEncoder().encode(state.body).buffer};
    }
    if(!state.status)throw Error("offline");
    return new Response("network",{status:state.status});
  }
  const script=readFileSync(new URL("../player/cabinet-sw.js",import.meta.url),"utf8");
  runInNewContext(script,{self,URL,caches,fetch,Response,crypto:webcrypto,release});
  async function download(sender=origin) {
    let saved,done;
    listeners.message({data:"keep-midway",origin:sender,ports:[{postMessage:value=>saved=value}],waitUntil:p=>done=p});
    await done;
    return saved;
  }
  function visit(path="?app=bricks",extra={}) {
    const request={method:"GET",mode:"navigate",url:origin+"/try/player/"+path,...extra};
    let result;
    listeners.fetch({request,respondWith:p=>result=p});
    return result;
  }
  return {state,download,calls,entries,visit};
}

test("Cabinet download requires opt-in, omits credentials, verifies the build and commits once",async()=>{
  const {state,download,calls,entries}=fixture();
  assert.equal(await download("https://other.invalid"),undefined);
  assert.equal(calls.length,0);
  assert.equal(await download(),true);
  assert.equal(calls[0][0],source);
  assert.deepEqual({...calls[0][1]},{credentials:"omit",redirect:"error",cache:"no-store",referrerPolicy:"no-referrer"});
  assert.deepEqual([...entries.keys()],[source]);
  state.body="unexpected login";
  assert.equal(await download(),false);
  assert.equal(await entries.get(source).text(),shell);
});

test("Only a network failure serves the isolated collection, removal disables fallback",async()=>{
  const {state,download,entries,visit}=fixture();
  assert.equal((await visit()).type,"error");
  await download();
  for(const status of [200,401,403,404,500]) {
    state.status=status;
    assert.equal((await visit()).status,status);
  }
  state.status=null;
  const fallback=await visit();
  assert.equal(await fallback.text(),shell);
  const csp=fallback.headers.get("Content-Security-Policy");
  assert.match(csp,/sandbox allow-scripts; default-src 'none'/);
  assert.match(csp,/script-src 'sha256-/);
  assert.doesNotMatch(csp,/allow-same-origin/);
  assert.equal(fallback.headers.get("cache-control"),"no-store");
  entries.delete(source);
  assert.equal((await visit()).type,"error");
});

test("Private, redirected, override, utility, and non-navigation requests remain untouched",async()=>{
  const {download,calls,visit}=fixture();
  await download();
  for(const path of ["profile","progress","run-keys.json","?app=checklist","?app=bricks&peer=1","?app=bricks&iroh=",
    "?app=bricks&seed=42","?app=bricks&app=bricks","?app=../bricks","club/pair.mjs",""])assert.equal(visit(path),undefined);
  for(const fields of [{method:"POST"},{mode:"cors"},{url:"https://other.invalid/try/player/?app=bricks"}])
    assert.equal(visit(undefined,fields),undefined);
  assert.equal(calls.length,1);
});

test("Store leaves the personalized player shell and its profile to the network",()=>{
  const listeners={};
  const self={location:new URL(origin+"/try/store/sw.js"),addEventListener:(name,fn)=>listeners[name]=fn};
  runInNewContext(readFileSync(new URL("../store/sw.js",import.meta.url),"utf8"),{self,URL});
  for(const path of ["/try/player","/try/player/?app=bricks","/try/player/profile","/try/player/progress","/try/player/run-keys.json"]) {
    const request={method:"GET",mode:"navigate",url:origin+path,headers:new Headers()};
    listeners.fetch({request,respondWith:()=>assert.fail("personalized HTML intercepted")});
  }
});

test("oracle (#27706, #27740): cabinet-sw.js activate deletes only older numeric id-player-midway-v<N> caches",async()=>{
  const baseScript=readFileSync(new URL("../player/cabinet-sw.js",import.meta.url),"utf8");
  for(const [script,current,deleted] of [
    [baseScript,"id-player-midway-v1",["id-player-midway-v0"]],
    [baseScript.replace('const name = "id-player-midway-v1";','const name = "id-player-midway-v2";'),"id-player-midway-v2",["id-player-midway-v0","id-player-midway-v1"]],
  ]){
    const keep=[current,"id-player-midway-v9","id-player-midway-v1-preview","id-super-shell-15","id-launchpad-shell-v2","id-launchpad-assets-v1"];
    const store=new Set([...keep,...deleted]);
    let activate,done,claimed=0;
    const self={
      location:new URL(origin+"/try/player/cabinet-sw.js"),
      addEventListener:(event,fn)=>{if(event==="activate")activate=fn;},
      clients:{claim(){claimed++;}},
    };
    runInNewContext(script,{self,URL,Number,caches:{keys:async()=>[...store],delete:async k=>store.delete(k)}});
    activate({waitUntil:p=>done=p});
    await done;
    assert.deepEqual([...store],keep);
    assert.equal(claimed,1);
  }
});
