import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";
import { origin } from "./launchpad-fixture.mjs";
import { keysPath, playerKeysPath } from "../src/run-evidence.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

test("WebView and web read identical public run keys from the configured host only",async t=>{
  // Use the release's catalog binding with an ephemeral signer and no game binaries.
  const {outputFiles}=await build({
    stdin:{resolveDir:process.cwd(),contents:`
      import site,{PublicLaunchpad as Catalog} from "./src/public.ts";
      import {runServices} from "./src/run-evidence.mjs";
      export class PublicLaunchpad extends Catalog {
        constructor(state,env){
          super(state,{...env,RUN_SERVICES:runServices(state.storage,env.PACKAGES,env.RUN_ISSUER_ORIGIN)});
        }
      }
      export default site;
    `},
    format:"esm",bundle:true,write:false,external:["cloudflare:*","node:*"],
  });
  const config={cf:{},workers:[{
    name:"launchpad",modules:[{type:"ESModule",path:"keys.mjs",contents:outputFiles[0].text}],
    compatibilityDate:"2026-10-01",compatibilityFlags:["nodejs_compat"],
    bindings:{RUN_ISSUER_ORIGIN:origin},
    durableObjects:{STORE:{className:"PublicLaunchpad",useSQLite:true}},
    r2Buckets:["PACKAGES","GRAPH_BLOBS"],d1Databases:{GRAPH:"graph-test"},
    serviceBindings:{STARTER:()=>new Response("Missing",{status:404})},
  }]};
  const mf=new Miniflare(convertV4MiniflareOptions?convertV4MiniflareOptions(config):config);
  t.after(()=>mf.dispose());
  const canonical=await mf.dispatchFetch(origin+keysPath);
  const player=await mf.dispatchFetch(origin+playerKeysPath);
  assert.equal(canonical.status,200);
  assert.equal(player.status,200);
  assert.equal(player.headers.get("cache-control"),"private, no-store");
  const registry=await canonical.json();
  assert.equal(registry.issuer,origin);
  assert.deepEqual(await player.json(),registry);
  assert.equal((await mf.dispatchFetch(origin+playerKeysPath,{method:"POST"})).status,405);
  assert.equal((await mf.dispatchFetch("https://alias.test"+playerKeysPath)).status,503);
});
