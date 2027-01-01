import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "node:http";
import { once } from "node:events";
import { createHash } from "node:crypto";
import { mkdtemp,readFile,rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { buildOfflineShell,publicOfflineRoots } from "../offline-shell-build.mjs";
import { validProgress } from "../player/saves.mjs";
import { saveReopenableProgress } from "../player/isolation/release-player.mjs";
import { defaultBudget } from "../player/isolation/sandbox.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { offlinePlan } from "../src/offline-install.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { privateOfflineService, privateProgressCommit } from "../src/offline-private-service.mjs";
import { fixture } from "./offline-install-fixture.mjs";
import { intakeFor } from "./takedown-accounts.mjs";
import { hash } from "./closure-fixture.mjs";
import { key,owner,hex,encode } from "./release-fixture.mjs";
import { owned } from "./owned-checklist-fixture.mjs";

const exported = async key=>[...new Uint8Array(await crypto.subtle.exportKey("raw",key))];
const sha256 = data=>createHash("sha256").update(data).digest("hex");

async function setup(t,bytes,grouped=false) {
  const f = await fixture(t,bytes && { bytes,actions:[
    { op:"input",text:"add a Milk",participant:1 },{ op:"touch",text:"check a",participant:1 },
  ] });
  const { host,record,db } = f;
  const signer = await key();
  const roots = publicOfflineRoots({ home:host.home,admission:await exported(host.authority),
    issuer:await exported(f.trust.key),permit:await exported(signer.publicKey),
    deviceBytes:4<<20,checkMs:5000 });
  const accounts = new PublisherAccounts(db);
  const access = { expires:Date.now()+60000,
    policy:{ host:{ label:"pilot",settings:{ pin:true,allowStale:true,retainMs:60000 } } } };
  const state = { access,status:"active",attempts:[],commits:new Map(),remote:null };
  const dir = await mkdtemp(join(tmpdir(),"private-progress-"));
  const progress = catalogDb(join(dir,"progress.db"));
  t.after(async()=>{ progress.close(); await rm(dir,{ recursive:true,force:true }); });
  const save = privateProgressCommit(progress);
  const entry = { ...record,title:"Checklist" };
  let collection;
  if (grouped) {
    const second = await f.publish(f.boot.manifest,"2");
    const next = offlinePlan({ ...record,query:{ ...record.query,version:"2",
      pin:{ binding:second.id,target:f.boot.manifest.id } } });
    collection = { scope:"Checklist versions",entries:[entry,{ ...next,title:"Checklist" }],
      popular:[record.id],recommended:[next.id] };
  }
  const service = privateOfflineService({
    storage:db,accounts,home:host.home,authority:host.authority,signingKey:signer.privateKey,
    archive:{
      read:(_,id)=>state.manifest??host.read(id),admission:(_,id)=>host.admission(id),
      status:()=>state.status,
    },
    ...(grouped ? { collection } : { entry }),
    commitProgress(row,signal) {
      state.attempts.push(row);
      const result = save(row,signal);
      if (!result.ok) return result;
      state.commits.set(row.head,row);
      state.remote = row.head;
      if (state.lose) {
        state.lose = false;
        progress.reopen();
        throw Error("Lost acknowledgement");
      }
      return result;
    },
    policy:{ eligible:()=>f.status.eligible,access:(_,id)=>state.denied===id ? null :
      state.changed===id ? { ...access,policy:{} } :
      state.progress===id ? { ...access,progress:true } : state.access },
    pack:async (_,id,signal,transfer)=>{
      if (transfer) await state.wait?.();
      const pack = f.serverPack(id);
      return state.blocked===id ? { ...pack,authorize:()=>false } : pack;
    },
  });
  return { ...f,state,roots,accounts,service,collection,progress };
}

function client({ accounts,service }) {
  const base = "https://private.test";
  const request = (path,body,cookie="",origin=base)=>new Request(base+path,{ method:"POST",
    headers:{ "content-type":"application/json",origin,cookie },body:JSON.stringify(body) });
  async function authenticate() {
    const pair = await key();
    const auth = body=>accounts.handle(request("/try/store/auth",body));
    const { options,ticket } = await (await auth({ op:"key" })).json();
    const signature = hex(await crypto.subtle.sign("Ed25519",pair.privateKey,encode(options.challenge)));
    const id = hex(await crypto.subtle.exportKey("raw",pair.publicKey));
    const result = await auth({ op:"finish",ticket,response:{ id,signature } });
    assert.equal(result.status,200);
    return result.headers.get("set-cookie").split(";")[0];
  }
  const epoch = crypto.randomUUID();
  const query = (op,params,cookie,origin)=>service(request("/private-install/",{ op,epoch,...params },cookie,origin));
  return { query,authenticate,request };
}

test("signed scope binds ranked versions, each approval and withdrawal belongs to its own pin",async t=>{
  const f = await setup(t,undefined,true);
  const { query,authenticate } = client(f);
  const cookie = await authenticate();
  const [a,b] = f.collection.entries;
  const response = await query("catalog",{},cookie);
  assert.equal(response.status,200);
  const { grant,proof,releases } = await response.json();
  assert.equal(grant.schema,"id.offline-collection/v1");
  assert.equal(grant.scope,"Checklist versions");
  assert.deepEqual(grant.selections,{ complete:[a.id,b.id],popular:[a.id],recommended:[b.id] });
  assert.deepEqual(releases.map(row=>row.binding.id),[a.query.pin.binding,b.query.pin.binding]);
  const keyPin = await crypto.subtle.importKey("raw",new Uint8Array(f.roots.permit),"Ed25519",false,["verify"]);
  const verify = value=>crypto.subtle.verify("Ed25519",keyPin,new Uint8Array(proof),encode(JSON.stringify(value)));
  assert.ok(await verify(grant));
  assert.ok(!await verify({ ...grant,selections:{ ...grant.selections,complete:[b.id] } }));
  const [first,second] = grant.items.map(({ grant })=>({
    session:grant.session,approval:grant.approval,installation:grant.plan.id }));
  const pack = { id:a.boot,members:f.boot.plan.rows.map(row=>row.object) };
  assert.equal((await query("status",first,cookie)).status,204);
  assert.equal((await query("status",second,cookie)).status,204);
  assert.equal((await query("status",{ ...first,installation:b.id },cookie)).status,410);
  assert.equal((await query("pack",{ ...pack,...first,installation:b.id },cookie)).status,410);
  assert.equal((await query("pack",{ ...pack,...first,installation:undefined },cookie)).status,400);
  f.state.changed = b.id;
  const conflict = await query("catalog",{},cookie);
  assert.equal(conflict.status,409,"cannot mix cache preferences");
  assert.equal(conflict.headers.get("x-id-offline-conflict"),"cache-policy");
  assert.match(conflict.headers.get("cache-control"),/private, no-store/);
  assert.equal(await conflict.text(),"","a conflict discloses no members or policies");
  const anonymous = await query("catalog");
  assert.equal(anonymous.status,401);
  assert.equal(anonymous.headers.has("x-id-offline-conflict"),false);
  f.state.status = "unavailable";
  const outage = await query("catalog",{},cookie);
  assert.equal(outage.status,503);
  assert.equal(outage.headers.has("x-id-offline-conflict"),false);
  f.state.status = "active";
  f.state.changed = null;
  f.state.wait = ()=>{ f.state.denied = a.id; };
  assert.equal((await query("pack",{ ...pack,...first },cookie)).status,410);
  assert.equal((await query("pack",{ ...pack,...second },cookie)).status,200);
  const after = await (await query("catalog",{},cookie)).json();
  assert.deepEqual(after.grant.items.map(item=>item.grant.plan.id),[b.id]);
  assert.deepEqual(after.grant.selections,{ complete:null,popular:null,recommended:[b.id] });
  assert.ok(await crypto.subtle.verify("Ed25519",keyPin,new Uint8Array(after.proof),encode(JSON.stringify(after.grant))));
});

test("only an exact guest restore can replace a prior save or enqueue an edit",async t=>{
  const f = await fixture(t);
  const install = await f.install();
  await install.advance();
  await install.advance();
  const { release } = await install.open();
  t.after(release.disconnect);
  const saved = [];
  const save = (snapshot,guest=release)=>saveReopenableProgress(guest,{ save:value=>saved.push(value) },
    snapshot,release.current,release.signal);
  const previous = (await release.run({ actions:[{ op:"snapshot" }] })).results[0];
  assert.ok(await save(previous));
  // The storage validator allows this size, but a fresh run cannot
  // ingest it. The second oracle is a guest silently dropping an edit.
  const large = "x".repeat(defaultBudget.inputBytes+1);
  assert.ok(validProgress(f.app,JSON.stringify({ state:large })));
  assert.equal(await save(large),false);
  assert.equal(await save("changed",{ run:()=>({ ok:true,results:["view",previous] }) }),false);
  assert.deepEqual(saved,[previous]);
});

test("checkpoint grants require the signed installation, account and current policy",async t=>{
  const f = await setup(t,undefined,true);
  const { query,authenticate } = client(f);
  const cookie = await authenticate();
  f.state.progress = f.record.id;
  const { grant } = await (await query("catalog",{},cookie)).json();
  const [a,b] = grant.items.map(row=>row.grant);
  assert.equal(a.progress,true);
  assert.equal(b.progress,undefined);
  const payload = JSON.stringify({ state:"private snapshot" });
  const edit = grant=>({ installation:grant.plan.id,session:grant.session,approval:grant.approval,
    payload,job:crypto.randomUUID(),base:null });
  const first = edit(a);
  assert.equal((await query("progress",edit(b),cookie)).status,403);
  assert.equal((await query("progress",{ ...first,installation:b.plan.id },cookie)).status,410);
  assert.equal((await query("progress",{ ...first,payload:'{"state":"x","log":"run"}' },cookie)).status,400);
  assert.equal((await query("progress",first,await authenticate())).status,401);
  assert.equal(f.state.commits.size,0);
  f.state.lose = true;
  assert.equal((await query("progress",first,cookie)).status,503);
  const ack = await query("progress",first,cookie);
  assert.deepEqual(await ack.json(),{ head:f.state.remote });
  assert.equal(f.state.commits.size,1);
  assert.deepEqual(f.progress.sql.exec("SELECT payload FROM offline_progress").toArray(),[{ payload }]);
  assert.equal((await query("progress",edit(a),cookie)).status,409);
  f.state.progress = null;
  assert.equal((await query("progress",first,cookie)).status,410);
  assert.equal(f.state.commits.size,1);
});

test("signed session required for plans and every pack, including after an async account change",async t=>{
  const f = await setup(t);
  const { accounts,record,state,boot,source,hide,roots } = f;
  const { query,authenticate,request } = client(f);
  assert.equal((await query("catalog")).status,401);
  const cookie = await authenticate();
  assert.equal((await query("catalog",{},cookie,"https://wrong.test")).status,403);
  assert.equal((await query("catalog",{ reader:owner },cookie)).status,400);
  const response = await query("catalog",{},cookie);
  assert.equal(response.status,200);
  assert.match(response.headers.get("cache-control"),/private, no-store/);
  const body = await response.json();
  assert.equal(body.grant.plan.id,record.id);
  assert.ok(!JSON.stringify(body).includes("sessionHash"));
  assert.ok(!JSON.stringify(body).includes("privateKey"));
  const keyPin = await crypto.subtle.importKey("raw",new Uint8Array(roots.permit),"Ed25519",false,["verify"]);
  const verify = grant=>crypto.subtle.verify("Ed25519",keyPin,new Uint8Array(body.proof),encode(JSON.stringify(grant)));
  assert.ok(await verify(body.grant));
  assert.equal(await verify({ ...body.grant,owner }),false);
  const { session,approval } = body.grant;
  const check = { session,approval };
  assert.equal((await query("status",check,cookie)).status,204);
  assert.equal((await query("status",check,await authenticate())).status,401);
  assert.equal((await query("status",{ ...check,epoch:crypto.randomUUID() },cookie)).status,401);
  const pack = { ...check,id:boot.id,members:boot.plan.rows.map(row=>row.object) };
  assert.equal((await query("pack",{ ...pack,members:[source.id] },cookie)).status,400);
  assert.equal((await query("pack",pack,cookie)).status,200);
  const report = await intakeFor(f);
  const unrelated = await report(source.id);
  await unrelated.suspend();
  assert.equal((await query("status",check,cookie)).status,204,"source was never in the boot set");
  const subset = { ...pack,members:[pack.members[0]] };
  const wire = await query("pack",subset,cookie);
  assert.equal(wire.status,200);
  const subsetHash = wire.headers.get("x-id-bundle-hash");
  assert.notEqual(subsetHash,boot.plan.hash);
  const partial = await report(subsetHash);
  await partial.suspend();
  assert.equal((await query("pack",subset,cookie)).status,410);
  assert.equal((await query("pack",pack,cookie)).status,200);
  await partial.clear();
  const subjects = [
    [record.query.pin.binding,"binding"],[hash(record.query.name),"name"],
    [record.query.namespace,"namespace-resolution"],[boot.manifest.file.hash],
    [record.id],[boot.bundle.object],[boot.plan.hash],[f.wasm.file.hash],[f.extra.id],[f.late.id],
  ];
  for (const [id,scope] of subjects) {
    const rule = await report(id,scope);
    assert.equal((await query("status",check,cookie)).status,204);
    await rule.suspend();
    for (const [op,input] of [["catalog",{}],["status",check],["pack",pack]]) {
      const denied = await query(op,input,cookie);
      assert.equal(denied.status,410);
      assert.equal(await denied.text(),"");
    }
    await rule.clear();
    assert.equal((await query("status",check,cookie)).status,204);
  }
  const late = await report(f.late.file.hash);
  state.wait = ()=>late.suspend();
  assert.equal((await query("pack",pack,cookie)).status,410);
  state.wait = null;
  await late.clear();
  assert.equal((await query("pack",pack,cookie)).status,200);
  const initial = state.access;
  state.access = null;
  assert.equal((await query("status",check,cookie)).status,410);
  state.access = { ...initial,policy:{ host:{ label:"changed",settings:{ allowStale:false } } } };
  assert.equal((await query("status",check,cookie)).status,410);
  state.access = initial;
  state.blocked = record.late[0];
  assert.equal((await query("status",check,cookie)).status,410);
  assert.equal((await query("pack",pack,cookie)).status,410);
  state.blocked = null;
  state.manifest = { status:"denied" };
  assert.equal((await query("status",check,cookie)).status,410);
  state.manifest = { status:"unavailable" };
  assert.equal((await query("status",check,cookie)).status,503);
  state.manifest = null;
  state.status = "unavailable";
  assert.equal((await query("status",check,cookie)).status,503);
  state.status = "revoked";
  assert.equal((await query("status",check,cookie)).status,410);
  state.status = "active";
  hide();
  hide(false);
  assert.equal((await query("status",check,cookie)).status,410);
  const next = (await (await query("catalog",{},cookie)).json()).grant;
  state.wait = ()=>accounts.handle(request("/try/store/auth",{ op:"logout" },cookie));
  assert.equal((await query("pack",{ ...pack,approval:next.approval },cookie)).status,401);
});

for (const withdrawal of ["catalog","takedown","member","progress"]) test("signed-in Store survives shutdown until withdrawal by "+withdrawal,
  { skip:!process.env.CHROME_BIN || !process.env.ID_OWNED_PLAYER,timeout:120000 },async t=>{
    const { wasm } = await owned();
    const grouped = withdrawal==="member";
    const f = await setup(t,wasm.bytes,grouped);
    const { host,record,db,accounts,service,roots } = f;
    const progress = withdrawal==="progress";
    if (progress) f.state.progress = record.id;
    const advertise = version=>db.transactionSync(()=>host.catalog.write({ id:owner },{ op:"publish",
      listing:{ namespace:owner,name:"test",version,title:"Checklist",description:"Private installation",
        shards:1,kind:"app",category:"tool",platforms:["Web"],tags:[] },
      filename:"checklist.wasm",sha256:record.variant.buildSha256,bytes:wasm.bytes.slice().buffer }));
    advertise("1");
    const decoder = await readFile("graph/brotli/target/wasm32-unknown-unknown/release/id_brotli_decoder.wasm");
    const decoderPin = sha256(decoder);
    const { files,client } = await buildOfflineShell({ privateHost:{ ...roots,ignored:"private-sentinel" },decoder,decoderPin });
    for (const { bytes } of files.values()) assert.equal(Buffer.from(bytes).includes("private-sentinel"),false);
    assert.equal(Buffer.from(client).includes("private-sentinel"),false);
    const errors = [], transfers = [], responses = [];
    const path = "/private-offline/";
    let origin;
    const server = createServer(async (req,res)=>{
      const url = new URL(req.url,origin);
      const send = (code,headers,data)=>{ res.writeHead(code,headers); res.end(data); };
      const reply = (data,type="text/html")=>send(200,{ "content-type":type,"cache-control":"private, no-store" },data);
      const json = value=>reply(JSON.stringify(value),"application/json");
      const forward = async response=>send(response.status,Object.fromEntries(response.headers),
        Buffer.from(await response.arrayBuffer()));
      try {
        if (url.pathname.startsWith(path)) {
          const file = files.get(req.url.slice(path.length)||"./");
          if (file) return send(200,file.headers,file.bytes);
        }
        const request = new Request(url,{ method:req.method,headers:req.headers,
          ...(req.method==="POST"?{ body:req,duplex:"half" }:{}) });
        if (url.pathname==="/try/store/auth") return await forward(await accounts.handle(request));
        if (url.pathname==="/try/player/profile") return json({ id:(await accounts.sessionInfo(request))?.id??null });
        if (url.pathname==="/try/store/api") return json(host.catalog.read(await accounts.actor(request)));
        if (url.pathname==="/private-install/") {
          const { op,id } = await request.clone().json();
          if (op==="pack") transfers.push(id);
          const response = await service(request);
          responses.push([op,response.status]);
          return await forward(response);
        }
        if (url.pathname==="/login") {
          if (await accounts.sessionInfo(request))
            return send(303,{ location:"/try/store/?id="+f.app,"cache-control":"no-store" });
          return reply('<dialog id="modal"><div id="form"></div></dialog><script type="module">'+
            'import {accountDialog} from "/try/store/account.mjs";accountDialog();</script>');
        }
        if (url.pathname==="/logout")
          return reply('<button>Sign out</button><script type="module">import {signOut} from "/try/store/account.mjs";'+
            'document.querySelector("button").onclick=signOut;</script>');
        if (url.pathname==="/private.mjs") return reply(client,"text/javascript");
        if (url.pathname==="/try/store/" || url.pathname==="/try/super/") {
          const html = await readFile(url.pathname.slice(5)+"index.html","utf8");
          return reply(html.replace("<body>","<body data-private-offline>")+
            '<aside data-offline-status></aside><script type="module" src="/private.mjs"></script>');
        }
        if (url.pathname==="/try/store/launchpad.wasm") return reply(
          await readFile(join(process.env.ID_OWNED_PLAYER,"apps/launchpad-web.wasm")),"application/wasm");
        // Store imports this one public registry. Do not expose other src modules.
        if (url.pathname==="/try/src/board-specs.mjs" ||
            /^\/try\/(store|player|super|community|platforms|services)\/[a-z0-9_./-]+\.(mjs|css|svg)$/.test(url.pathname)) {
          const file = url.pathname;
          const source = ["/try/store/runtime.mjs","/try/player/midway.mjs"].includes(file) ?
            "../id/examples/roc-web-wasm/web/"+file.split("/").at(-1) : file.slice(5);
          const type = file.endsWith(".mjs")?"text/javascript":file.endsWith(".css")?"text/css":"image/svg+xml";
          try { return reply(await readFile(source),type); }
          catch { if (file.endsWith(".mjs")) errors.push("missing "+file); }
        }
        send(404,{},"");
      } catch (error) { errors.push(error.name); res.destroy(); }
    });
    async function start(port) {
      server.listen(port,"127.0.0.1");
      await once(server,"listening");
      origin = "http://localhost:"+server.address().port;
    }
    async function stop() {
      if (!server.listening) return;
      const closed = once(server,"close");
      server.close();
      server.closeAllConnections();
      await closed;
    }
    await start(0);
    const port = server.address().port;
    const profile = await mkdtemp(join(tmpdir(),"private-install-"));
    let context;
    async function launch() {
      context = await chromium.launchPersistentContext(profile,{ executablePath:process.env.CHROME_BIN,
        headless:true,viewport:{ width:390,height:844 },hasTouch:true });
      context.setDefaultTimeout(10000);
      await context.routeWebSocket("**/*",socket=>socket.close());
      const page = context.pages()[0]??await context.newPage();
      page.on("pageerror",error=>errors.push(error.name));
      return page;
    }
    t.after(async()=>{
      if (errors.length || t.passed===false) t.diagnostic(JSON.stringify({ errors,responses:responses.slice(-12) }));
      await context?.close();
      await stop();
      await rm(profile,{ recursive:true,force:true });
    });
    const first = await launch();
    const authenticator = await context.newCDPSession(first);
    await authenticator.send("WebAuthn.enable");
    await authenticator.send("WebAuthn.addVirtualAuthenticator",{ options:{ protocol:"ctap2",transport:"internal",
      hasResidentKey:true,hasUserVerification:true,isUserVerified:true,automaticPresenceSimulation:true } });
    const tap = (page,name)=>page.getByRole("button",{ name,exact:true }).tap();
    if (grouped) f.state.changed = f.collection.entries[1].id;
    await first.goto(origin+"/login");
    await tap(first,"Create a publisher ID");
    await first.waitForURL(url=>url.pathname==="/try/store/");
    if (grouped) {
      const notice = first.locator("[data-offline-status]");
      await notice.filter({ hasText:/conflicting cache policies/ }).waitFor();
      assert.match(await notice.textContent(),/different catalogs/);
      assert.equal(await first.getByRole("button",{ name:"Keep offline" }).count(),0);
      assert.equal(transfers.length,0);
      f.state.changed = null;
      await first.reload();
    }
    const card = first.getByRole("region",{ name:"Offline copy" });
    await card.getByRole("button",{ name:"Keep offline" }).waitFor();
    assert.equal(transfers.length,0);
    await tap(first,"Keep offline");
    await card.getByText("Ready offline.",{ exact:true }).waitFor();
    assert.deepEqual(transfers,[record.boot,...record.late]);
    await tap(first,"Open offline");
    await card.getByText(/Offline play/).waitFor();
    // The Store may advertise version 2. Always prefer the last-used
    // version, and offer version 2 only with its own signed permit.
    advertise("2");
    await first.reload();
    await card.getByText("Ready offline.",{ exact:true }).waitFor();
    assert.match(await card.innerText(),/Version 1 · Build/);
    assert.equal(await first.getByRole("button",{ name:"View Store version" }).count(),grouped ? 1 : 0);
    assert.deepEqual(transfers,[record.boot,...record.late]);
    const home = origin+path;
    await first.goto(origin+"/try/super/");
    const link = first.getByRole("link",{ name:"Open offline library" });
    await link.waitFor({ state:"attached" });
    assert.equal(await link.getAttribute("href"),"/private-offline/");
    await first.locator("#menu").tap();
    await tap(first,"Offline apps");
    if (grouped) {
      const preview = first.getByRole("region",{ name:"Offline set" });
      for (const [kind,versions] of [["Popular",["1"]],["Recommended",["2"]],["Complete set",["1","2"]]]) {
        await tap(first,kind);
        await preview.getByText(/Checklist versions/).waitFor();
        const labels = await preview.getByRole("listitem").allTextContents();
        assert.deepEqual(labels,versions.map(v=>"Checklist · "+v+" · Build "+record.variant.buildSha256.slice(0,12)));
        assert.deepEqual(transfers,[record.boot,...record.late]);
        if (kind!=="Complete set") await tap(first,"All offline apps");
      }
      await tap(first,"Resume set download");
      await first.getByText(/Set pinned. Select each app/).waitFor();
      assert.match(await preview.innerText(),/0 bytes missing.*4 of 4 packs pinned/);
      await tap(first,"All offline apps");
    }
    await tap(first,"Checklist · 1 · Last used");
    await first.getByText("Ready offline.",{ exact:true }).waitFor();
    // No connected visit to the offline page. Store prepared the shell.
    assert.equal(await first.evaluate(async url=>(await navigator.serviceWorker.getRegistration(url))?.scope,home),home);
    await context.close();
    context = null;
    await stop();

    let cold = await launch();
    assert.ok((await cold.goto(home)).fromServiceWorker());
    await tap(cold,"Unlock offline apps");
    await tap(cold,"Checklist · 1 · Last used");
    await tap(cold,"Open offline");
    await cold.getByText(/Offline play.*last-known permission/).waitFor();
    await tap(cold,"Start app");
    await cold.getByText("Ready",{ exact:true }).waitFor();
    if (progress) await context.setOffline(true);
    await cold.getByLabel("App command").fill("add a Milk");
    await tap(cold,"Send command");
    await cold.getByLabel("App view").filter({ hasText:"Milk" }).waitFor();
    if (progress) {
      await cold.getByText(/Private updates are waiting/).waitFor();
      assert.equal(f.state.attempts.length,0);
      await context.close();
      cold = await launch();
      await context.setOffline(true);
      assert.ok((await cold.goto(home)).fromServiceWorker());
      await tap(cold,"Unlock offline apps");
      await tap(cold,"Checklist · 1 · Last used");
      await tap(cold,"Open offline");
      await tap(cold,"Start app");
      await cold.getByLabel("App view").filter({ hasText:"Milk" }).waitFor();
      await cold.getByText(/Private updates are waiting/).waitFor();
      f.state.lose = true;
      await start(port);
      const ack = cold.waitForResponse(r=>r.url()===origin+"/private-install/" && r.status()===200 &&
        r.request().postDataJSON()?.op==="progress");
      await context.setOffline(false);
      await ack;
      assert.equal(f.state.commits.size,1);
      assert.equal(f.state.attempts.length,2);
      const [one,two] = f.state.attempts;
      assert.deepEqual(one,two);
      assert.equal(one.installation,record.id);
      assert.deepEqual(Object.keys(JSON.parse(one.payload)),["state"]);
      assert.match(one.payload,/Milk/);
      f.progress.sql.exec("UPDATE offline_progress SET head=? WHERE owner=?",hash("another device"),one.owner);
      await cold.getByLabel("App command").fill("add b Bread");
      await tap(cold,"Send command");
      await cold.getByText(/Your progress needs review/).waitFor();
      assert.match(await cold.getByLabel("App view").innerText(),/Bread/);
      assert.equal(f.state.commits.size,1);
      await cold.evaluate(owner=>{
        localStorage.setItem("id-save-paused/v1/"+owner,"yes");
        dispatchEvent(new Event("id-backup-preference"));
      },one.owner);
      await cold.getByText(/Private sync is paused/).waitFor();
      const count = f.state.attempts.length;
      await cold.getByLabel("App command").fill("add c Tea");
      await tap(cold,"Send command");
      await cold.getByLabel("App view").filter({ hasText:"Tea" }).waitFor();
      assert.equal(f.state.attempts.length,count);
      await context.setOffline(true);
      await stop();
    }
    const previous = await cold.getByLabel("App view").elementHandle();
    await context.setOffline(true);
    if (withdrawal==="catalog") f.hide();
    else if (grouped) f.state.denied = record.id;
    else {
      const report = await intakeFor(f);
      await (await report(f.late.file.hash)).suspend();
    }
    await start(port);
    await context.setOffline(false);
    await cold.getByText(/withdrawn. Opening is blocked/).waitFor();
    assert.ok(responses.some(([op,code])=>op==="status" && code===410));
    assert.equal(await previous.textContent(),"");
    assert.equal(await cold.getByLabel("App command").count(),0);
    assert.deepEqual(transfers,[record.boot,...record.late]);
    // A new unlock while disconnected must honor the prior ruling.
    await tap(cold,"Lock library");
    await context.setOffline(true);
    await tap(cold,"Unlock offline apps");
    await tap(cold,"Checklist · 1 · Last used");
    await cold.getByText(/withdrawn. Opening is blocked/).waitFor();
    assert.equal(await cold.getByRole("button",{ name:"Open offline" }).count(),0);
    if (grouped) {
      await tap(cold,"All offline apps");
      await tap(cold,"Checklist · 2");
      await tap(cold,"Open offline");
      await cold.getByText(/Offline play.*last-known permission/).waitFor();
      assert.deepEqual(transfers,[record.boot,...record.late]);
    }
    await context.setOffline(false);
    const other = await context.newPage();
    await other.goto(origin+"/logout");
    await tap(other,"Sign out");
    await cold.getByText(/^Locked/).waitFor();
    await tap(cold,"Unlock offline apps");
    await cold.getByText(/Cannot unlock/).waitFor();
    assert.doesNotMatch(await cold.locator("body").innerText(),/Checklist|Milk/);
    assert.deepEqual(errors,[]);
    t.diagnostic("Passkey, consent, two authenticated packs, Super, cold command, persistent "+withdrawal+" withdrawal and sign-out.");
  });
