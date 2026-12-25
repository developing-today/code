// Real isolated Launchpad Worker, two Android-like sessions and a guest.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { origin } from "./launchpad-fixture.mjs";
import { mf } from "./save-browser-worker.mjs";
if(process.argv.length!==2)throw Error("Usage: node test/id-open-browser.mjs");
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
    await page.goto(home+"?account=1");
    await page.locator("#device-id:enabled").tap();
    await page.locator("#active-profile .id-person").waitFor();
  }
  return page;
}
try{
  const {port}=await mf.ready;
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN,args:["--no-proxy-server","--ignore-certificate-errors",
    "--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"]});
  const a=await device(true);
  const id=await a.evaluate(async()=> (await (await fetch("/try/player/profile")).json()).id);
  const b=await device(true);
  const owner=await b.evaluate(async()=> (await (await fetch("/try/player/profile")).json()).id);
  const storeLink=link=>home+"#open="+encodeURIComponent(link);
  const modal=b.locator("#link-resolver");
  const results=modal.locator(".id-link-results > div");
  await b.evaluate(async ({id,owner})=>{
    const r=await fetch("/try/community/profiles",{method:"POST",headers:{"content-type":"application/json"},
      body:JSON.stringify({op:"pet",owner,subject:id,pet:"Checkers"})});
    if(!r.ok) throw Error("Could not save nickname.");
  },{id,owner});
  // Oracle: user approval gates every navigation, private aliases only enter
  // the local match set on request, and ambiguous matches stay separate.
  await b.goto(storeLink("id:checkers"));
  await modal.waitFor();
  await results.getByRole("button",{name:"Checkers",exact:true}).waitFor();
  assert.equal(await b.locator("#player").isVisible(),false);
  await modal.getByText("Include my private nicknames").tap();
  await modal.getByText("Include my private nicknames").waitFor({state:"hidden"});
  assert.equal(await results.count(),1);
  await modal.getByLabel("Match preference").selectOption("ask");
  await modal.getByText("Include my private nicknames").tap();
  await modal.getByText(/2 matches/).waitFor();
  assert.equal(await results.count(),2);
  assert.equal(await results.locator("a").getAttribute("href"),"/try/community/?id="+id);
  assert.ok(await b.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
  if(process.env.FLEET_OUTPUT_DIR)await b.screenshot({path:process.env.FLEET_OUTPUT_DIR+"/link-choices.png"});
  await modal.getByText("Close",{exact:true}).tap();
  await b.locator("#search").fill("id:app:checkers");
  await b.locator("#search").press("Enter");
  await modal.locator('input[aria-label="ID link"]').waitFor();
  assert.equal(await modal.getByLabel("ID link",{exact:true}).inputValue(),"id:app:checkers");
  await results.getByRole("button",{name:"Checkers",exact:true}).tap();
  await b.locator("#player").waitFor();
  assert.match(await b.locator("#session").getAttribute("src"),/app=checkers/);
  await b.goto(storeLink("id:app/checkers?unknown=1"));
  await modal.getByText(/unsupported ID link/).waitFor();
  assert.equal(await results.count(),0);
  await modal.getByText("Close",{exact:true}).tap();
  // Oracle: unknown application contexts never downgrade to a general user
  // link. A known one resolves the private nickname only after consent and
  // exports a full stable ID with the selected scope.
  await b.goto(storeLink("id:user/"+id+"?app=missing-catalog-app&view=profile"));
  await modal.getByText(/different resolver/).waitFor();
  assert.equal(await results.count(),0);
  await modal.getByText("Close",{exact:true}).tap();
  await b.goto(storeLink("id:u/Checkers?app=checkers&view=profile"));
  await modal.getByText("Include my private nicknames").tap();
  await results.locator("a").waitFor();
  assert.equal(await results.locator("a").getAttribute("href"),"/try/community/?id="+id+"&app=checkers");
  assert.equal(await results.locator("code").textContent(),"id:user/"+id+"?app=checkers&view=profile");
  await results.locator("a").tap();
  await b.locator("#profile .id-preview").waitFor();
  assert.equal(new URL(b.url()).searchParams.get("app"),"checkers");
  await b.getByRole("button",{name:"Copy app profile link"}).waitFor();
  assert.equal(await b.getByText("View checkers in Store").getAttribute("href"),"/try/store/?id=checkers");
  assert.equal(await b.getByText("General profile",{exact:true}).getAttribute("href"),"/try/community/?id="+id);
  await b.goto(storeLink("id:user/"+id));
  await results.locator("a").waitFor();
  assert.equal(await results.locator("a").getAttribute("href"),"/try/community/?id="+id);
  await results.locator("a").tap();
  await b.locator("#profile .id-preview").waitFor();
  const guest=await device(false);
  await guest.goto(storeLink("id:page/"+"a".repeat(32)));
  await guest.locator("#link-resolver .id-link-results a").waitFor();
  assert.equal(await guest.getByText("Include my private nicknames").isVisible(),false);
  assert.deepEqual(errors,[]);
  console.log("Verified Store confirmation, Checkers launch, nickname disambiguation, unsupported constraints, user and page links.");
} catch(error) {
  for(const p of tabs) console.log(p.url(),(await p.locator("body").innerText()).slice(-500));
  throw error;
} finally {await browser?.close();await mf.dispose();}
