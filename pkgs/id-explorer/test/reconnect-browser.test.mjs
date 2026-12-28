import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "node:http";
import { once } from "node:events";
import { build } from "esbuild";
import { chromium } from "playwright-core";

test("Chromium reloads encrypted checkpoints and retries a lost foreground response in a service worker",
  { skip:!process.env.CHROME_BIN,timeout:60000 },async t=>{
    const js = await build({ platform:"browser",format:"esm",bundle:true,write:false,external:["node:zlib"],
      entryPoints:["test/reconnect-browser-fixture.mjs"] });
    const ledger = new Map(), attempts = [];
    const server = createServer(async (request,response)=>{
      if (request.url==="/commit" && request.method==="POST") {
        const chunks = [];
        for await (const chunk of request) chunks.push(chunk);
        const id = request.headers["x-operation"], body = Buffer.concat(chunks).toString();
        attempts.push([request.headers["x-client"],id,body]);
        if (!ledger.has(id)) ledger.set(id,body);
        response.writeHead(attempts.length===1 ? 503 : 200).end();
        return;
      }
      if (request.url==="/") response.writeHead(200,{ "Content-Type":"text/html" }).end("<!doctype html>");
      else if (request.url==="/fixture.mjs")
        response.writeHead(200,{ "Content-Type":"text/javascript" }).end(js.outputFiles[0].contents);
      else if (request.url==="/worker.mjs")
        response.writeHead(200,{ "Content-Type":"text/javascript" }).end(
          'import { installWorker } from "./fixture.mjs"; installWorker();');
      else response.writeHead(404).end();
    });
    server.listen(0,"127.0.0.1");
    await once(server,"listening");
    t.after(()=>server.close());
    const origin = "http://127.0.0.1:"+server.address().port;
    const browser = await chromium.launch({ executablePath:process.env.CHROME_BIN });
    t.after(()=>browser.close());
    const context = await browser.newContext();
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror",error=>errors.push(String(error)));
    const cdp = await context.newCDPSession(page);
    let registrationId;
    cdp.on("ServiceWorker.workerRegistrationUpdated",({ registrations })=>{
      for (const item of registrations) if (item.scopeURL===origin+"/") registrationId=item.registrationId;
    });
    await cdp.send("ServiceWorker.enable");
    await page.goto(origin);
    await page.evaluate(async ()=>{
      const api = await import("/fixture.mjs");
      window.device = api.device;
      window.secret = await api.newKey();
      window.different = await api.newKey();
      await navigator.serviceWorker.register("/worker.mjs",{ type:"module" });
      window.registration = await navigator.serviceWorker.ready;
      window.client = await device(secret,"foreground");
      await client.start();
    });
    await context.setOffline(true);
    const staged = await page.evaluate(async ()=>{
      await client.stage("edit-1","private-progress");
      const pending = await client.pending();
      const registrationRequested = !!client.state.registration && await client.state.registration.then(()=>true);
      const other = await device(different,"observer");
      const wrongKey = await other.pending().then(()=>false,()=>true);
      other.close();
      client.state.account = "switched";
      const switched = await client.pending().then(()=>false,error=>error.code==="forbidden");
      client.state.account = client.host.owner;
      const db = await new Promise(resolve=>{
        const request = indexedDB.open("id.private-reconnect/v1");
        request.onsuccess = ()=>resolve(request.result);
      });
      const envelope = async table=>new Promise(resolve=>{
        const request = db.transaction(table).objectStore(table).getAll();
        request.onsuccess = ()=>resolve(request.result);
      });
      const rows = [...await envelope("jobs"),...await envelope("parts")];
      db.close();
      return { count:pending.length, wrongKey, switched, encrypted:rows.length>=3 &&
        rows.every(row=>row.data instanceof ArrayBuffer && row.iv.length===12) &&
        !/private-progress|browser-private-user|edit-1/.test(JSON.stringify(rows)),
        tag:client.state.client.tag, registrationRequested };
    });
    const { tag,...checks } = staged;
    assert.deepEqual(checks,{ count:1,wrongKey:true,switched:true,encrypted:true,registrationRequested:true });
    assert.deepEqual(attempts,[]);
    await context.setOffline(false);
    await page.waitForFunction(()=>client.state.events.some(row=>row.state==="retry"));
    assert.equal(attempts.length,1);
    assert.equal(attempts[0][0],"foreground");
    assert.equal(await page.evaluate(async ()=>{
      client.close();
      const channel = new MessageChannel();
      const ready = new Promise(resolve=>{ channel.port1.onmessage=()=>resolve(); });
      window.workerDone = new Promise(resolve=>{
        navigator.serviceWorker.addEventListener("message",event=>{
          if (event.data?.type==="drained") resolve(event.data.status);
        });
      });
      registration.active.postMessage(secret,[channel.port2]);
      await ready;
      window.client = await device(secret,"observer");
      return (await client.pending()).length;
    }),1);
    assert.ok(registrationId);
    // Deliver a real Chromium SyncEvent without waiting for a browser-
    // chosen background schedule. No foreground client remains active.
    await cdp.send("ServiceWorker.dispatchSyncEvent",{ origin,registrationId,tag,lastChance:false });
    const wake = await page.evaluate(async ()=>({ status:await workerDone,pending:(await client.pending()).length }));
    assert.deepEqual(wake,{ status:{ state:"idle",completed:1,blocked:0 },pending:0 });
    assert.equal(attempts.length,2);
    assert.equal(attempts[1][0],"worker");
    assert.deepEqual(attempts[0].slice(1),attempts[1].slice(1));
    assert.deepEqual([...ledger.values()],["private-progress"]);
    assert.equal(await page.evaluate(async ()=>{
      client.close();
      window.client = await device(secret,"restart");
      const status = await client.start();
      client.state.client.close();
      client.close();
      return status.completed;
    }),0);
    assert.equal(attempts.length,2);
    assert.deepEqual(errors,[]);
    t.diagnostic("Chromium online wake, one lost acknowledgement, worker replay, one durable remote edit");
  });
