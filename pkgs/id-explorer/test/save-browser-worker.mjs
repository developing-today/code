// The same HTTPS workerd instance serves the staged UI and real isolated data stores.
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { build } from "esbuild";


const require=createRequire(import.meta.url);
const {Miniflare,convertV4MiniflareOptions}=createRequire(require.resolve("wrangler"))("miniflare");
const {outputFiles}=await build({
  entryPoints:["src/public.ts"],bundle:true,format:"esm",write:false,external:["cloudflare:*","node:*"],
});
const types={html:"text/html",js:"text/javascript",mjs:"text/javascript",css:"text/css",
  wasm:"application/wasm",json:"application/json"};
async function assets(req) {
  const path=new URL(req.url).pathname;
  if (!path.startsWith("/try/")) return new Response(null,{status:404});
  const file="built"+path+(path.endsWith("/") ? "index.html" : "");
  try {
    return new Response(await readFile(file),{
      headers:{"content-type":types[file.split(".").pop()] || "application/octet-stream"},
    });
  } catch (error) {
    if (error.code==="ENOENT") return new Response(null,{status:404});
    throw error;
  }
}
const options={
  host:"127.0.0.1",port:0,https:true,cf:{},
  workers:[{
    name:"launchpad",modules:[{type:"ESModule",path:"public.mjs",contents:outputFiles[0].text}],
    compatibilityDate:"2026-10-01",compatibilityFlags:["nodejs_compat"],
    durableObjects:{STORE:{className:"PublicLaunchpad",useSQLite:true}},
    serviceBindings:{STARTER:assets},d1Databases:{GRAPH:"android-test"},
    r2Buckets:["GRAPH_BLOBS","PACKAGES"],
  }],
};
export const mf=new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
