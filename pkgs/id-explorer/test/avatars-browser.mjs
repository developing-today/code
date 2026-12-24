// Two independent mobile sessions. The hosted Worker serves the real staged pages.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { origin } from "./launchpad-fixture.mjs";
import { mf } from "./save-browser-worker.mjs";
if(process.argv.length!==2)throw Error("Usage: node test/avatars-browser.mjs");
if(process.env.ID_BROWSER_FONTS)process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const errors=[];
let browser;
async function mobile(){
  const p=await browser.newPage({ignoreHTTPSErrors:true,serviceWorkers:"block",isMobile:true,hasTouch:true,
    userAgent:"Mozilla/5.0 Android IDLaunchpadAndroid/1.0",viewport:{width:360,height:760}});
  p.on("pageerror",error=>errors.push(error.message));p.setDefaultTimeout(12000);
  return p;
}
try{
  const {port}=await mf.ready;
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN,args:["--no-proxy-server",
    "--ignore-certificate-errors","--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"]});
  const a=await mobile();
  await a.goto(origin+"/try/store/?account=1");
  await a.locator("#device-id:enabled").tap();
  const id=await a.evaluate(async()=> (await (await fetch("/try/player/profile")).json()).id);
  await a.goto(origin+"/try/community/");
  const page=a.locator("#profile");
  await page.locator(".id-presets summary").tap();
  const classic=await page.locator(".id-presets bdi").last().innerText();
  await page.locator(".id-presets button").last().tap();
  assert.equal(await page.getByLabel("Public alias").inputValue(),classic);
  await page.locator(".id-presets summary").tap();
  await page.getByLabel("Public alias").fill("Bluebird");
  await page.getByLabel("About me · public").fill("Likes <trees> & birds");
  await page.getByText("Change avatar",{exact:true}).tap();
  const png=await a.evaluate(()=>{
    const canvas=document.createElement("canvas");canvas.width=120;canvas.height=40;
    const g=canvas.getContext("2d");g.fillStyle="#ff0000";g.fillRect(0,0,120,40);
    g.fillStyle="#00ff00";g.fillRect(40,0,40,40);
    return canvas.toDataURL().split(",")[1];
  });
  await page.locator('input[type="file"]').setInputFiles({name:"tile.png",mimeType:"image/png",buffer:Buffer.from(png,"base64")});
  await page.getByText(/Picture ready/).waitFor();
  await page.locator(".id-confirm").tap();
  await page.getByText("Profile saved.",{exact:true}).waitFor();
  const path=await page.getByText("Profile link",{exact:true}).getAttribute("href");
  assert.equal(path,"/try/community/?id="+id);
  await a.goto(origin+"/try/player/?app=irc");
  const room=a.locator("[data-public-room][data-primary]");
  await room.locator(".public-composer textarea").fill("Birdsong at noon");
  await room.locator(".public-composer button[type=submit]").tap();
  await room.getByText("Posted publicly.").waitFor();
  const guest=await mobile();
  await guest.goto(origin+path);
  const view=guest.locator("#profile");
  await view.getByText("Likes <trees> & birds",{exact:true}).waitFor();
  await view.locator(".id-recent a").filter({hasText:"Birdsong at noon"}).waitFor();
  const pixel=await view.locator(".id-preview canvas").evaluate(c=>[c.width,c.height,...c.getContext("2d").getImageData(16,16,1,1).data]);
  assert.deepEqual(pixel,[32,32,0,255,0,255]);
  assert.equal(await view.locator(".id-confirm").count(),0);
  assert.ok(await guest.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  if(process.env.FLEET_OUTPUT_DIR)await guest.screenshot({path:process.env.FLEET_OUTPUT_DIR+"/profile-public.png"});
  // The owner's photo and public ID-derived marks are independent.
  await view.locator(".id-presets summary").tap();
  await view.locator(".id-presets svg").first().waitFor();
  assert.equal(await view.locator(".id-presets canvas").evaluate(c=>c.width),9);
  const original=await view.locator(".id-presets svg").first().evaluate(n=>n.outerHTML);
  const code=await view.locator(".id-presets").getByText(/V2 preset code/).innerText();
  assert.match(code,/p2:[0-9a-z]{8}$/);
  assert.equal(await view.locator(".id-picture,.id-presets button").count(),0);
  assert.equal(await view.locator(".id-presets bdi").last().innerText(),classic);
  await guest.evaluate(()=>Object.defineProperty(navigator,"clipboard",{value:undefined,configurable:true}));
  await view.getByText("Copy ID link",{exact:true}).tap();
  assert.equal(await view.getByLabel("Link to copy").inputValue(),"id:user/"+id);
  assert.ok(await guest.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));

  // Locks survive a reroll. Reloading proves we saved actual choices, and
  // changing traits must never change what guests see under ID presets.
  await a.goto(origin+path);
  await page.locator(".id-picture summary").first().tap();
  const style=page.locator(".id-portrait-options > label > select");
  assert.equal(await style.inputValue(),"photo");
  await style.selectOption("legacy");
  assert.equal(await page.locator(".id-preview canvas").evaluate(c=>c.width),9);
  await page.getByRole("button",{name:"Revert",exact:true}).tap();
  assert.equal(await page.locator(".id-preview canvas").evaluate(c=>c.width),32);
  await page.getByLabel("Choose hue 267 degrees",{exact:true}).tap();
  assert.equal(await page.getByLabel("Choose my hue").inputValue(),"267");
  await style.selectOption("pinned");
  await page.locator(".id-traits summary").tap();
  const base=page.locator('select[aria-label="Animal"]'),hat=page.locator('select[aria-label="Headwear"]');
  await base.selectOption("Dolphin");
  await hat.selectOption("Wizard");
  for(const lock of ["Lock animal","Lock headwear"]) {
    const checkbox=page.getByLabel(lock,{exact:true});
    await checkbox.evaluate(el=>el.scrollIntoView({block:"center"}));
    await checkbox.check();
  }
  const preview=page.locator(".id-portrait-live svg");
  const before=await page.locator(".id-traits select").evaluateAll(nodes=>nodes.map(n=>n.value));
  const reroll=page.getByRole("button",{name:"Reroll unlocked"});
  await reroll.evaluate(el=>el.scrollIntoView({block:"center"}));
  await reroll.tap();
  assert.equal(await base.inputValue(),"Dolphin");
  assert.equal(await hat.inputValue(),"Wizard");
  const after=await page.locator(".id-traits select").evaluateAll(nodes=>nodes.map(n=>n.value));
  assert.notDeepEqual(after,before);
  await preview.waitFor();
  assert.ok(await a.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  if(process.env.FLEET_OUTPUT_DIR)await a.screenshot({path:process.env.FLEET_OUTPUT_DIR+"/avatar-editor.png"});
  await page.locator(".id-confirm").tap();
  await page.getByText("Profile saved.",{exact:true}).waitFor();
  await a.reload();
  await page.locator(".id-picture summary").first().tap();
  assert.deepEqual(await page.locator(".id-traits select").evaluateAll(nodes=>nodes.map(n=>n.value)),after);
  await guest.reload();
  await view.locator(".id-preview svg").waitFor();
  await view.locator(".id-presets summary").tap();
  assert.equal(await view.locator(".id-presets svg").first().evaluate(n=>n.outerHTML),original);
  assert.equal(await view.locator(".id-presets").getByText(/V2 preset code/).innerText(),code);
  await page.locator(".id-traits summary").tap();
  await page.getByRole("button",{name:"Keep all in v3"}).tap();
  await preview.locator(".id-portrait-trim").waitFor();
  assert.deepEqual(await page.locator(".id-traits select").evaluateAll(nodes=>nodes.slice(0,8).map(n=>n.value)),after.slice(0,8));
  await page.getByRole("button",{name:"Revert",exact:true}).tap();
  assert.equal(await preview.locator(".id-portrait-trim").count(),0);
  for(const lock of ["Lock animal","Lock headwear"]) await page.getByLabel(lock,{exact:true}).check();
  await page.getByRole("button",{name:"Keep locked in v3"}).tap();
  await page.getByLabel("Crest",{exact:true}).selectOption("Bolt");
  assert.equal(await base.inputValue(),"Dolphin");
  assert.equal(await hat.inputValue(),"Wizard");
  assert.ok(await a.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await page.locator(".id-confirm").tap();
  await page.getByText("Profile saved.",{exact:true}).waitFor();
  await guest.reload();
  await view.locator(".id-preview .id-portrait-trim").waitFor();
  await a.reload();
  await page.locator(".id-picture summary").first().tap();
  assert.equal(await page.getByLabel("Crest",{exact:true}).inputValue(),"Bolt");
  assert.equal(await base.inputValue(),"Dolphin");
  assert.equal(await hat.inputValue(),"Wizard");
  await guest.goto(origin+path+"&offline=1");
  assert.equal(await guest.locator("#profile").innerText(),"Profiles are available on Launchpad.");
  assert.deepEqual(errors,[]);
  console.log("Verified picture crop, profile links, presets, locks, reroll, persistence, guest isolation and public activity");
}finally{await browser?.close();await mf.dispose();}
