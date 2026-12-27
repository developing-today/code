// Run only on Fleet's GitHub-hosted runner from pkgs/mcpx/worker.
// The two Workers, KV, D1 and upstream catalog fixture are disposable.
import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { readFile } from "node:fs/promises";
import { build } from "esbuild";
import { Miniflare, convertV4MiniflareOptions } from "miniflare";

const origin = "https://mcpx.security.cab";
const resource = origin + "/mcp";
const workerRoot = new URL("../", import.meta.url);
const pmRoot = new URL("../../../../pm-stack/pm-service/", import.meta.url);
const file = url => decodeURIComponent(url.pathname);

async function modules(entry, harness=false) {
  const entryOptions = harness ? {
    stdin: { resolveDir:file(workerRoot), loader:"js", contents:`
      import main from "./src/index.ts";
      import { handleManagedMcp, managedBearer } from "./src/managed-mcp.ts";
      import { searchLaunchpadCatalog } from "./src/launchpad-mcp.ts";
      export default { fetch(request,env) {
        const bearer=managedBearer(request);
        const path=new URL(request.url).pathname;
        // Test-only transport injection; real policy, provider and PM RPC.
        if(bearer!==undefined && (path==="/mcp"||path==="/")) {
          return handleManagedMcp(request,bearer,env.PM_MANAGED_AUTHORITY,
            (grant,args)=>searchLaunchpadCatalog(grant,args,(url,init)=>env.CATALOG_FIXTURE.fetch(new Request(url,init))));
        }
        return main.fetch(request,env);
      } };
    ` }
  } : { entryPoints:[file(entry)] };
  const result = await build({
    ...entryOptions, bundle:true, format:"esm", platform:"browser",
    external:["cloudflare:workers"], write:false, target:"es2022",
  });
  return [{ type:"ESModule",path:"bundle.mjs",contents:result.outputFiles[0].text }];
}
async function migrate(db, name) {
  const raw = await readFile(new URL("migrations/" + name, pmRoot),"utf8");
  const ddl = raw.replace(/^--.*$/gm,"");
  const trigger = /CREATE TRIGGER[\s\S]*?\nEND;/g;
  const ordinary = ddl.replace(trigger,"").split(";").map(x=>x.trim()).filter(Boolean);
  for (const sql of [...ordinary,...Array.from(ddl.matchAll(trigger),x=>x[0])]) {
    assert.equal((await db.prepare(sql).run()).success,true);
  }
}

const [gatewayModules,pmModules] = await Promise.all([
  modules(new URL("src/index.ts",workerRoot),true),
  modules(new URL("src/mcpx-private-entrypoint.ts",pmRoot)),
]);
const catalogFixture = `
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.hostname !== "id-launchpad.developing-today.workers.dev" ||
        url.pathname !== "/try/player/catalog.json" || url.search ||
        request.headers.has("authorization") || request.headers.has("cookie")) {
      return new Response("Unexpected outbound request",{status:502});
    }
    const count = Number(await env.FIXTURE_CALLS.get("catalog") ?? "0");
    await env.FIXTURE_CALLS.put("catalog",String(count+1));
    return new Response(JSON.stringify([
      {id:"maze-example",title:"Maze Example",description:"Test item",service:false},
      {id:"other-maze",title:"Other Maze",description:"Second item",service:false},
      {id:"private-maze",title:"Private Maze",description:"Never projected",service:false,private:true},
    ]),{headers:{"content-type":"application/json"}});
  }
};
`;
const mf = new Miniflare(convertV4MiniflareOptions({
  host:"127.0.0.1", port:0,
  workers:[
    {
      name:"gateway", compatibilityDate:"2025-09-15", modules:gatewayModules,
      kvNamespaces:["OAUTH_KV"],
      bindings:{ BRIDGE_BASE:"https://unavailable.invalid", MACHINE_BEARER:"pmat_invalid_legacy_candidate" },
      serviceBindings:{PM_MANAGED_AUTHORITY:{name:"pm-authority",entrypoint:"McpxPrivateAuthority"},CATALOG_FIXTURE:"catalog-fixture"},
      outboundService:"denied-fixture",
    },
    {
      name:"pm-authority", compatibilityDate:"2025-09-15", modules:pmModules,
      d1Databases:["PM_AUTH_DB"],
      bindings:{
        PM_OAUTH_ISSUER:"https://accounts.google.com",PM_MCPX_MANAGEMENT:"enabled",PM_MCPX_AUTHORITY:"enabled",
        PM_MCPX_OWNER_ACCOUNT:"fixture-owner",PM_MCPX_OWNER_BINDING:"fixture-binding",PM_MCPX_OWNER_SUB:"fixture-google-sub",
      },
      outboundService:"denied-fixture",
    },
    { name:"catalog-fixture", compatibilityDate:"2025-09-15", modules:true, script:catalogFixture, kvNamespaces:["FIXTURE_CALLS"], outboundService:"denied-fixture" },
    { name:"denied-fixture", compatibilityDate:"2025-09-15", modules:true, script:`export default {fetch(){return new Response(null,{status:502})}}` },
  ],
}));

try {
  await mf.ready;
  const calls = await mf.getKVNamespace("FIXTURE_CALLS","catalog-fixture");
  const catalogCalls = async () => Number(await calls.get("catalog") ?? 0);
  const db = await mf.getD1Database("PM_AUTH_DB","pm-authority");
  for (const name of ["0002_mcpx_clients.sql","0003_mcpx_access_tokens.sql"]) await migrate(db,name);
  const id = "mcpx_" + randomBytes(16).toString("hex");
  const secret = randomBytes(32).toString("base64url");
  const digest = createHash("sha256").update(secret).digest("hex");
  const now = Math.floor(Date.now()/1000);
  const policy = {
    name:"Graph catalog fixture",scopes:["launchpad:catalog:read"],
    aliases:[{name:"find_apps",tool:"launchpad.catalog.search",params:{
      query:{kind:"fixed",value:"maze"},limit:{kind:"fixed",value:1},
    }}],
  };
  await db.prepare("INSERT INTO pm_mcpx_client (client_id,owner_account,owner_binding,policy_json,secret_digest,revision,created_at,changed_at,expires_at) VALUES (?,?,?,?,?,1,?,?,?)")
    .bind(id,"fixture-owner","fixture-binding",JSON.stringify(policy),digest,now,now,now+900).run();
  const postToken = target => mf.dispatchFetch(origin + "/token",{
    method:"POST",headers:{"content-type":"application/x-www-form-urlencoded"},
    body:new URLSearchParams({grant_type:"client_credentials",client_id:id,client_secret:secret,resource:target}),
  });
  assert.equal((await postToken("https://wrong.invalid/mcp")).status,400);
  const exchange = await postToken(resource);
  assert.equal(exchange.status,200);
  assert.equal(exchange.headers.get("cache-control"),"no-store");
  const minted = await exchange.json();
  assert.match(minted.access_token,/^pmat_[A-Za-z0-9_-]{43}$/);
  assert.equal(minted.token_type,"Bearer");
  assert.equal(minted.scope,"launchpad:catalog:read");
  assert.ok(minted.expires_in > 0 && minted.expires_in <= 300);
  assert.ok(!("refresh_token" in minted));

  const rpc = (method,params = {}, bearer = minted.access_token) => mf.dispatchFetch(resource,{
    method:"POST",headers:{authorization:"Bearer " + bearer,"content-type":"application/json"},
    body:JSON.stringify({jsonrpc:"2.0",id:1,method,params}),
  });
  const discovered = await (await rpc("tools/list")).json();
  assert.deepEqual(discovered.result.tools.map(x=>x.name),["find_apps"]);
  assert.deepEqual(discovered.result.tools[0].inputSchema.properties,{});
  assert.equal((await rpc("tools/call",{name:"launchpad.catalog.search"})).status,403);
  assert.equal((await rpc("tools/call",{name:"find_apps",arguments:{limit:12}})).status,400);
  assert.equal(await catalogCalls(),0);
  const called = await rpc("tools/call",{name:"find_apps"});
  assert.equal(called.status,200);
  const payload = (await called.json()).result;
  assert.ok(!payload.isError, "Provider returned " + payload.content[0].text + "; fixture calls=" + await catalogCalls());
  const result = JSON.parse(payload.content[0].text);
  assert.equal(result.length,1);
  assert.equal(result[0].id,"maze-example");
  assert.equal(await catalogCalls(),1);

  const audit = (await db.prepare("SELECT kind,alias,outcome FROM pm_mcpx_client_audit ORDER BY seq").all()).results;
  assert.deepEqual(audit,[
    {kind:"created",alias:null,outcome:null},
    {kind:"usage",alias:null,outcome:"denied"},
    {kind:"usage",alias:null,outcome:"denied"},
    {kind:"usage",alias:"find_apps",outcome:"allowed"},
  ]);
  const stored = JSON.stringify((await db.prepare("SELECT * FROM pm_mcpx_access_token").all()).results);
  assert.ok(!stored.includes(minted.access_token) && !stored.includes(secret));

  await db.prepare("UPDATE pm_mcpx_client SET revoked_at=?,changed_at=?,revision=revision+1 WHERE client_id=?").bind(now,now,id).run();
  assert.equal((await rpc("tools/list")).status,401);
  assert.equal((await rpc("tools/call",{name:"find_apps"})).status,401);
  assert.equal((await rpc("tools/list",{},"pmat_invalid_legacy_candidate")).status,401);
  assert.equal((await postToken(resource)).status,401);
  assert.equal(await catalogCalls(),1);
  console.log("MCPX_PM_NAMED_BINDING_INTEGRATION_OK");
} finally {
  await mf.dispose();
}
