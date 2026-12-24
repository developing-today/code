// Oracle: the same non-exportable device key authenticates a real posting
// session after expiry. Explicit logout and external targets stay signed out.
import assert from "node:assert/strict";
import {chromium} from "playwright-core";
import {mf} from "./save-browser-worker.mjs";

let browser;
try {
  const {port}=await mf.ready;
  browser=await chromium.launch({args:["--no-proxy-server","--ignore-certificate-errors",
    "--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"]});
  const page=await browser.newPage({ignoreHTTPSErrors:true});
  const home="https://id.test/try/player/?app=phpbb";
  await page.route("**/try/player/?app=*",r=>r.fulfill({contentType:"text/html",body:"<main>Forum</main>"}));
  for(const file of ["store/device-id.mjs","community/target.mjs"])
    await page.route("**/try/"+file,r=>r.fulfill({path:file,contentType:"text/javascript"}));
  const open=()=>page.evaluate(async()=>{
    const m=await import("/try/store/device-id.mjs");
    await Promise.all([m.openDeviceSession(),m.openDeviceSession()]);
    const user=await (await fetch("/try/player/profile")).json();
    return {id:user.id,device:await m.deviceID()};
  });
  await page.goto(home);
  const first=await open();
  assert.match(first.id,/^u-[0-9a-f]{64}$/);
  assert.equal(first.id,"u-"+first.device);
  const posted=await page.evaluate(async viewer=>{
    const response=await fetch("/try/graph/api",{method:"POST",headers:{"content-type":"application/json","x-id-viewer":viewer},
      body:JSON.stringify({room:"forum",text:"Public test",nonce:crypto.randomUUID()})});
    return {ok:response.ok,body:await response.text()};
  },first.id);
  assert.ok(posted.ok,posted.body);
  await page.context().clearCookies();
  await page.reload();
  assert.deepEqual(await open(),first);
  await page.evaluate(async()=>{
    (await import("/try/store/device-id.mjs")).rememberSignOut(true);
    await fetch("/try/store/auth",{method:"POST",headers:{"content-type":"application/json"},body:'{"op":"logout"}'});
  });
  await page.reload();
  assert.equal((await open()).id,null);
  await page.evaluate(async()=>{
    const m=await import("/try/store/device-id.mjs");
    m.rememberSignOut(false);
    for(const path of ["/try/player/?peer=other","/try/store/?android=abc","/try/player/?cabinet=1"])
      if(m.automaticRoute(new URL(path,location.href)))throw Error(path);
    if(!m.automaticRoute(new URL("/try/store/?account=1",location.href)))throw Error("/try/store/?account=1");
  });
  console.log("PASS: verified device ID, public forum post, session renewal, logout and route isolation");
} finally {await browser?.close();await mf.dispose()}
