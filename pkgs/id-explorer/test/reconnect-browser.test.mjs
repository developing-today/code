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
      const registrationResult = await client.state.registration.then(()=>"registered",error=>{
        // Chromium headless-shell can expose SyncManager yet explicitly
        // disable scheduling. No browser flags or permissions are changed.
        if (error.name==="UnknownError" && error.message.includes("Background Sync is disabled"))
          return "disabled";
        throw error;
      });
      const other = await device(different,"observer");
      const wrongKey = await other.pending().then(()=>false,error=>error.code==="checkpoint");
      const blocked = (await other.start()).state==="blocked";
      other.state.client.close();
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
      return { count:pending.length, wrongKey, blocked, switched, encrypted:rows.length>=3 &&
        rows.every(row=>row.data instanceof ArrayBuffer && row.iv.length===12) &&
        !/private-progress|browser-private-user|edit-1/.test(JSON.stringify(rows)),
        tag:client.state.client.tag, registrationResult };
    });
    const { tag,registrationResult,...checks } = staged;
    assert.ok(["registered","disabled"].includes(registrationResult));
    t.diagnostic("Chromium Background Sync registration "+registrationResult);
    assert.deepEqual(checks,{ count:1,wrongKey:true,blocked:true,switched:true,encrypted:true });
    assert.deepEqual(attempts,[]);
    await context.setOffline(false);
    await page.waitForFunction(()=>client.state.events.some(row=>row.state==="retry"));
    assert.equal(attempts.length,1);
    assert.equal(attempts[0][0],"foreground");
    const foreground = await page.evaluate(() => client.state.spans);
    assert.equal(foreground.length,1);
    assert.equal(foreground[0].outcome,"failed");
    assert.ok(foreground[0].transferredBytes >= attempts[0][2].length);
    assert.equal(await page.evaluate(async ()=>{
      client.close();
      const channel = new MessageChannel();
      const ready = new Promise(resolve=>{ channel.port1.onmessage=()=>resolve(); });
      window.workerDone = new Promise(resolve=>{
        navigator.serviceWorker.addEventListener("message",event=>{
          if (event.data?.type==="drained") {
            window.workerSpans = event.data.spans;
            resolve(event.data.status);
          }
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
    const worker = await page.evaluate(() => window.workerSpans);
    assert.equal(worker.length,1);
    assert.equal(worker[0].query,"push");
    assert.equal(worker[0].outcome,"complete");
    assert.equal(worker[0].transferredBytes,foreground[0].transferredBytes);
    assert.notEqual(worker[0].trace.traceId,foreground[0].trace.traceId);
    assert.doesNotMatch(JSON.stringify([worker,foreground]),/edit-1|private-progress|browser-private-user|account-history/);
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
    // The browser may refuse scheduling or never run a closed tab.
    // Force that refusal even on a profile where registration succeeds.
    await context.setOffline(true);
    assert.deepEqual(await page.evaluate(async ()=>{
      window.client = await device(secret,"deferred");
      let denied = false;
      client.host.background = { async register() {
        denied = true;
        throw new DOMException("Background Sync unavailable","NotAllowedError");
      } };
      await client.start();
      await client.stage("edit-2","next-start");
      await client.state.client.wake();
      const pending = await client.pending();
      client.state.client.close();
      client.close();
      return { denied,queued:pending.length };
    }),{ denied:true,queued:1 });
    await context.setOffline(false);
    assert.deepEqual(await page.evaluate(async ()=>{
      window.client = await device(secret,"restart");
      const status = await client.start();
      const pending = await client.pending();
      client.state.client.close();
      client.close();
      return { completed:status.completed,queued:pending.length };
    }),{ completed:1,queued:0 });
    assert.equal(attempts.length,3);
    assert.equal(attempts[2][0],"restart");
    assert.deepEqual([...ledger.values()],["private-progress","next-start"]);
    assert.deepEqual(errors,[]);
    t.diagnostic("Chromium online wake, worker replay after lost acknowledgement, refused scheduling and next-client drain");
  });
