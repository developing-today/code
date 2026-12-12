// Exercise the actual SQLite Durable Object in Wrangler's local runtime.
// This test bundle has no deployment entry point or production bindings.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { build } from "esbuild";
const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

const { outputFiles } = await build({
  stdin: {
    contents: `
      export { Launchpad } from "./src/index.ts";
      export default {
        fetch(request, env) {
          return env.STORE.get(env.STORE.idFromName("test")).fetch(request);
        }
      };
    `,
    resolveDir: process.cwd(),
  },
  format:"esm", bundle:true, write:false, external:["cloudflare:*"],
});
const options = {
  workers:[{
    name:"store",
    modules:[{type:"ESModule",path:"store-worker.mjs",contents:outputFiles[0].text}],
    compatibilityDate:"2026-10-01",
    durableObjects:{ STORE:{className:"Launchpad",useSQLite:true} },
  }],
};
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
try {
  const origin = "https://id.test";
  const id = "u-"+"a".repeat(64);
  const call = async body=>{
    const res = await mf.dispatchFetch(origin+"/try/store/api",{
      headers:{origin,"content-type":"application/json","x-publisher":id,"x-curator":"0"},
      method:body?"POST":"GET",body:body?JSON.stringify(body):undefined,
    });
    if (!res.ok) throw new Error(res.status+" "+await res.text());
    return res;
  };
  // Oracle: the manifest and bytes survive separate real Worker requests.
  const listing = {namespace:id,name:"A / B",title:"A",description:"A",kind:"app",
    platforms:["Terminal"],topology:"global",version:"1"};
  const result = await (await call({op:"publish",listing,filename:"test.dat",base64:"YWJj"})).json();
  assert.ok(result.id);
  await call({op:"ping",id:result.id,shard:1});
  assert.equal(await (await call({op:"download",id:result.id})).text(),"abc");
  const row = (await (await call()).json()).listings.find(item=>item.id === result.id);
  assert.deepEqual([row.namespace,row.users,row.active,row.downloads,row.shardPeak],[id,1,1,1,1]);
  console.log("Verified catalog and attachments in workerd");
} finally { await mf.dispose(); }
