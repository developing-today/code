// Real isolated Launchpad Worker, two Android-like sessions and a guest.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { origin } from "./launchpad-fixture.mjs";
import { mf } from "./save-browser-worker.mjs";
if(process.argv.length!==2)throw Error("Usage: node test/people-browser.mjs");
if(process.env.ID_BROWSER_FONTS)process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const home=origin+"/try/store/", graph=origin+"/try/graph/", social=origin+"/try/player/?app=irc";
const errors=[],tabs=[];
let browser;
async function device(signed){
  const page=await browser.newPage({ignoreHTTPSErrors:true,serviceWorkers:"block",userAgent:"Mozilla/5.0 Android IDLaunchpadAndroid/1.0",
    viewport:{width:360,height:760},isMobile:true,hasTouch:true});
  page.on("pageerror",e=>errors.push(e.message));
  page.setDefaultTimeout(12000);tabs.push(page);
  if(signed){
    // Public Launchpad now starts a device session on its ordinary route.
    await page.goto(home);
    await page.locator("#active-profile .id-person").waitFor({state:"attached"});
  }else{
    await page.addInitScript(()=>localStorage.setItem("id.launchpad.signed-out/v1","yes"));
  }
  return page;
}
const sheet=p=>p.locator(".id-inspector[open]");
const close=p=>sheet(p).getByText("Done",{exact:true}).tap();
const shot=async (p,file)=>{if(process.env.FLEET_OUTPUT_DIR)await p.screenshot({path:process.env.FLEET_OUTPUT_DIR+"/"+file+".png"});};
async function save(p,name){
  const view=sheet(p);
  await view.getByLabel(/^(Public alias|Private nickname)$/).fill(name);
  await view.getByRole("button",{name:/^Save (public profile|nickname)$/}).tap();
  await view.locator(".id-feedback").filter({hasText:/saved|Following/}).waitFor();
}
try{
  const {port}=await mf.ready;
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN,args:["--no-proxy-server","--ignore-certificate-errors",
    "--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"]});
  const a=await device(true);
  const id=await a.evaluate(async()=> (await (await fetch("/try/player/profile")).json()).id);
  assert.ok(!await a.locator("#active-profile").evaluate((node,id)=>node.innerText.includes(id.slice(-8))||node.querySelector(".id-person").title.includes(id.slice(-8)),id));
  // Oracle: an opt-in ID in the parent must disappear before the profile closes.
  await a.goto(home+"?account=1&manage=1");
  const account=a.locator("#modal[open] .account-details");
  await account.locator("summary").tap();
  const ownerCode=account.locator(":scope > code");
  assert.equal(await ownerCode.textContent(),"");
  await account.locator(".id-person i :is(svg,canvas)").first().waitFor();
  const name=await account.locator(".id-person bdi").innerText();
  assert.ok(name && !name.includes(id.slice(-8)));
  await account.getByLabel("Show account IDs").check();
  assert.equal(await ownerCode.textContent(),id);
  await a.locator("#edit-profile").tap();
  await sheet(a).getByLabel(/Streamer mode/).check();
  assert.equal(await ownerCode.textContent(),"");
  await close(a);
  assert.equal(await account.getByLabel(/Streamer mode/).isChecked(),true);
  assert.equal(await account.getByLabel("Show account IDs").isDisabled(),true);
  assert.ok(!(await account.innerText()).includes(id.slice(-8)));
  assert.equal(await account.locator(".id-person bdi").innerText(),name);
  await account.getByLabel(/Streamer mode/).uncheck();
  assert.equal(await ownerCode.textContent(),id);
  await account.getByLabel("Show account IDs").uncheck();
  assert.equal(await ownerCode.textContent(),"");
  const number=parseInt(id.slice(-6),16);
  const hue=(number+120)%360;
  // Oracle: leave immediately, without awaiting the POST or the status.
  // The next game must load the new server value, even on a cold navigation.
  await a.goto(origin+"/try/player/?app=chess");
  const card=a.locator('.player-card[data-account="launchpad"]');
  await card.locator("summary").click();
  await card.locator("input").fill("Swift Heron");
  await card.locator("button").click();
  await a.goto(origin+"/try/player/?app=fleet-five");
  await card.waitFor();
  assert.equal(await card.locator("input").inputValue(),"Swift Heron");
  const confirmed=await a.evaluate(async id=>{
    const res=await fetch("/try/community/profiles",{method:"POST",
       headers:{"content-type":"application/json"},body:JSON.stringify({op:"lookup",ids:[id]})});
    return (await res.json()).people[0].alias;
  },id);
  assert.equal(confirmed,"Swift Heron");
  console.log("Verified immediate game switch after saving a public alias");
  await a.goto(home);
  await a.locator("#profile-settings").tap();
  await sheet(a).getByLabel("Show account IDs").check();
  await sheet(a).getByLabel("Use my true color").uncheck();
  await sheet(a).getByLabel("Choose my hue").fill(String(hue));
  await save(a,"River Finch");
  await sheet(a).getByText("True color · "+number,{exact:true}).waitFor();
  await sheet(a).getByText("How is true color calculated?",{exact:true}).tap();
  const explanation=await sheet(a).getByText(/The last six digits of this public ID/).innerText();
  assert.ok(explanation.includes(id.slice(-6)+" in hexadecimal"));
  assert.ok(explanation.includes("leaves "+(number%360)+","));
  await shot(a,"profile");
  await close(a);
  await a.goto(graph);
  await a.locator(".graph-account bdi").filter({hasText:"River Finch"}).waitFor();
  assert.ok((await a.locator(".graph-account small").innerText()).endsWith(id.slice(-8)));
  await shot(a,"graph");
  console.log("Verified active app account on the local collection");
  await a.goto(social);
  const room="[data-public-room][data-primary]";
  await a.locator(room+" .public-composer textarea").fill("Heron by the bank");
  await a.locator(room+" .public-composer button[type=submit]").tap();
  await a.locator(room).getByText("Posted publicly.").waitFor();
  const b=await device(true);
  const named=p=>p.locator(room+" li .stamp .id-person").first();
  await b.goto(social);
  await named(b).filter({hasText:"River Finch"}).waitFor();
  const fixed=await named(b).locator("small").innerText();
  assert.equal(fixed,"");
  const swatch=()=>named(b).locator("i").evaluate(el=>el.style.backgroundColor);
  const chosen=await swatch();
  await named(b).tap();
  await sheet(b).getByLabel("Always show true colors").check();
  assert.notEqual(await swatch(),chosen);
  await save(b,"Heron friend");
  await sheet(b).getByLabel("Show account IDs").check();
  await sheet(b).getByLabel(/Streamer mode/).check();
  assert.equal(await named(b).locator("small").innerText(),"");
  assert.equal(await named(b).locator("bdi").innerText(),"Heron friend");
  assert.ok(!(await sheet(b).innerText()).includes(id.slice(-4)));
  await sheet(b).getByLabel(/Streamer mode/).uncheck();
  await sheet(b).getByLabel("Show account IDs").uncheck();
  await shot(b,"nickname");
  await close(b);
  await b.reload();
  await named(b).filter({hasText:"Heron friend"}).waitFor();
  assert.notEqual(await swatch(),chosen);
  assert.equal(await named(b).locator("small").innerText(),fixed);
  await shot(b,"chat");
  await a.goto(home+"?profile=1");
  await save(a,"River Otter");await close(a);
  const guest=await device(false);
  await guest.goto(graph);
  await guest.locator(".graph-account").getByText("Signed out",{exact:true}).waitFor();
  await guest.goto(social);
  await named(guest).filter({hasText:"River Otter"}).waitFor();
  assert.equal(await named(guest).getAttribute("title"),"River Otter");
  assert.equal(await swatch()!==chosen,true);
  await b.reload();
  await named(b).filter({hasText:"Heron friend"}).waitFor();
  await named(b).tap();await save(b,"");await close(b);
  await named(b).filter({hasText:"River Otter"}).waitFor();
  assert.equal(await named(b).locator("small").innerText(),fixed);
  assert.ok(await b.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  assert.deepEqual(errors,[]);
  console.log("Verified private names, clearing, public rename, stable short ID, and independent color policy");
}catch(e){
  for(const [i,p] of tabs.entries()){
    console.error(i,(await p.locator("body").innerText()).slice(0,350),errors.slice(0,4));
    await shot(p,"fail"+i);
  }
  throw e;
}finally{await browser?.close();await mf.dispose();}
