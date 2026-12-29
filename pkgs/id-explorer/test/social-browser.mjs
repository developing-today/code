// Usage: node test/social-browser.mjs (no arguments), after staging community/
// and player/club/identity.mjs into built/try/. No live accounts or networks.
import assert from "node:assert/strict";
import {chromium} from "playwright-core";
import {origin,signIn} from "./launchpad-fixture.mjs";
import {mf} from "./save-browser-worker.mjs";

if(process.argv.length!==2)throw Error("Usage: node test/social-browser.mjs");
let browser;
const errors=[];
const home=origin+"/try/community/";
const tap=(p,name)=>p.getByRole("button",{name,exact:true}).tap();
async function account(){
  const {actor,cookie}=await signIn(mf);
  const p=await browser.newPage({ignoreHTTPSErrors:true,viewport:{width:360,height:760},hasTouch:true,isMobile:true});
  p.setDefaultTimeout(12000);
  p.on("pageerror",e=>errors.push(e.message));
  const cut=cookie.indexOf("=");
  await p.context().addCookies([{name:cookie.slice(0,cut),value:cookie.slice(cut+1),url:origin,secure:true,httpOnly:true}]);
  return {p,actor};
}
try{
  const {port}=await mf.ready;
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN,args:["--no-sandbox","--no-proxy-server",
    "--ignore-certificate-errors","--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"]});
  const a=await account(),b=await account();
  await a.p.goto(home+"?id="+b.actor);
  await tap(a.p,"Follow");
  await a.p.getByRole("button",{name:"Unfollow"}).waitFor();
  await tap(a.p,"Add friend");
  await a.p.getByRole("button",{name:"Cancel request"}).waitFor();
  assert.equal(await a.p.locator(".id-dm").count(),0);
  await b.p.goto(home);
  await b.p.getByRole("button",{name:/Friends & messages.*pending/}).tap();
  await b.p.locator(".id-social .id-person").first().tap();
  await tap(b.p,"Accept request");
  await tap(b.p,"Message");
  await b.p.getByLabel("Direct message").fill("Private hello");
  await tap(b.p,"Send");
  await b.p.locator(".id-dm-out p").filter({hasText:"Private hello"}).waitFor();
  await a.p.reload();
  await tap(a.p,"Message");
  await a.p.locator(".id-dm-in p").filter({hasText:"Private hello"}).waitFor();
  // The received message is already mounted when the preferences change.
  const sender=a.p.locator(".id-dm-in .id-person-label").first();
  const name=await sender.locator("bdi").innerText();
  assert.ok(name && !name.includes(b.actor.slice(-8)));
  assert.equal(await sender.innerText(),name);
  await a.p.getByLabel("Show account IDs").check();
  assert.ok((await sender.innerText()).includes(b.actor.slice(-8)));
  assert.equal(await sender.getAttribute("title"),b.actor);
  await a.p.getByLabel(/Streamer mode/).check();
  assert.equal(await sender.innerText(),name);
  assert.equal(await sender.getAttribute("title"),name);
  for(const {p} of [a,b])assert.ok(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  assert.deepEqual(errors,[]);
  console.log("Two signed-in mobile sessions followed, requested, accepted, sent and read a private message.");
}finally{await browser?.close();await mf.dispose();}
