// Exercise the actual SQLite Durable Object in Wrangler's local runtime.
// This test bundle has no deployment entry point or production bindings.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { build } from "esbuild";
import { createHash } from "node:crypto";
if (process.argv.length!==2 && !(process.argv.length===3 && process.argv[2]==="--load"))
  throw new Error("Usage: node test/store-worker.mjs [--load]");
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
    r2Buckets:["PACKAGES"],
    durableObjects:{ STORE:{className:"Launchpad",useSQLite:true} },
  }],
};
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
try {
  const origin = "https://id.test";
  const id = "u-"+"a".repeat(64);
  const call = async (body, publisher = id)=>{
    const res = await mf.dispatchFetch(origin+"/try/store/api",{
      headers:{origin,"content-type":"application/json","x-publisher":publisher,"x-curator":"0"},
      method:body?"POST":"GET",body:body?JSON.stringify(body):undefined,
    });
    if (!res.ok) throw new Error(res.status+" "+await res.text());
    return res;
  };
  // Oracle: the manifest and bytes survive separate real Worker requests.
  const listing = {namespace:id,name:"A / B",title:"A",description:"A",kind:"app",primaryGenre:"utility",
    platforms:["Terminal"],topology:"global",version:"1"};
  const result = await (await call({op:"publish",listing,filename:"test.dat",base64:"YWJj"})).json();
  assert.ok(result.id);
  await call({op:"ping",id:result.id,shard:1});
  assert.equal(await (await call({op:"download",id:result.id})).text(),"abc");
  const row = (await (await call()).json()).listings.find(item=>item.id === result.id);
  assert.deepEqual([row.namespace,row.users,row.active,row.downloads,row.shardPeak],[id,1,1,1,1]);
  // Stale commands from a superseded tab must preserve the current lease.
  const started = Date.now();
  const visit = async (offset, revision, op = "ping") => (await call({
    op, owner:id, id:result.id, shard:1, lease:{session:"tab-test-"+offset, started:started+offset, revision},
  })).json();
  assert.equal((await visit(0,1)).applied,true);
  assert.equal((await visit(1,1)).applied,true);
  assert.equal((await visit(0,2,"leave")).applied,false);
  assert.equal((await visit(1,2)).applied,true);
  assert.equal((await visit(1,4,"leave")).applied,true);
  assert.equal((await visit(1,3)).applied,false);
  const closed = (await (await call()).json()).listings.find(item=>item.id === result.id);
  assert.deepEqual([closed.users,closed.active,closed.peak],[1,0,1]);
  await Promise.all(["b","c"].map(char=>call({op:"ping",id:result.id,shard:1},"u-"+char.repeat(64))));
  const joined = (await (await call()).json()).listings.find(item=>item.id === result.id);
  assert.deepEqual([joined.users,joined.active,joined.peak,joined.shardPeak],[3,2,2,2]);
  // Oracle: Worker and R2 accept the exact SHA-256 file, reject a changed
  // payload and preserve the previous release after a failed replacement.
  const bytes = Buffer.alloc(2 * 1048576 + 37, 89);
  const sha256 = createHash("sha256").update(bytes).digest("hex");
  const reserve = async () => (await (await call({
    op:"prepare", listing:{...listing,version:"2"}, filename:"large.dat", size:bytes.length, sha256,
  })).json()).upload;
  const upload = async body => mf.dispatchFetch(origin+"/try/store/api?upload="+await reserve(),{
    headers:{origin,"content-type":"application/octet-stream","x-publisher":id,"x-curator":"0"},
    method:"PUT", body,
  });
  const put = await upload(bytes);
  if (!put.ok) throw new Error(put.status+" "+await put.text());
  assert.equal((await put.json()).id,result.id);
  const invalid = Buffer.from(bytes);
  invalid[31] ^= 1;
  assert.equal((await upload(invalid)).status,422);
  const downloaded = await call({op:"download",id:result.id});
  assert.deepEqual(Buffer.from(await downloaded.arrayBuffer()),bytes);
  const updated = (await (await call()).json()).listings.find(item=>item.id === result.id);
  assert.deepEqual([updated.sha256,updated.size,updated.version,updated.downloads],[sha256,bytes.length,"2",2]);
  console.log("Verified catalog, ordered leases, inline attachments and R2 uploads in workerd");
  if (process.argv[2]==="--load") {
    const {exercisePopulation}=await import("./store-population.mjs");
    await exercisePopulation(mf);
  }
} finally { await mf.dispose(); }
