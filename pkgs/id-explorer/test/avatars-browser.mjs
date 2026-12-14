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
  const id=await a.locator("#active-profile .id-person").getAttribute("title");
  await a.goto(origin+"/try/community/");
  const page=a.locator("#profile");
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
  await guest.goto(origin+path+"&offline=1");
  assert.equal(await guest.locator("#profile").innerText(),"Profiles are available on Launchpad.");
  assert.deepEqual(errors,[]);
  console.log("Verified public picture crop, profile links, guest isolation and public activity");
}finally{await browser?.close();await mf.dispose();}
