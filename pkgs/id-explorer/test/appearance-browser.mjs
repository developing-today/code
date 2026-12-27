// Run against the staged /try/ tree and the public Worker in an isolated browser.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { origin } from "./launchpad-fixture.mjs";
import { mf } from "./save-browser-worker.mjs";
import { appearanceKey, defaults } from "../community/appearance.mjs";

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const errors=[];
let browser;
try {
  const {port}=await mf.ready;
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN,args:[
    "--no-proxy-server","--ignore-certificate-errors",
    "--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND",
  ]});
  const context=await browser.newContext({
    ignoreHTTPSErrors:true, serviceWorkers:"block", viewport:{width:360,height:740},
    isMobile:true, hasTouch:true, colorScheme:"dark",
  });
  context.setDefaultTimeout(12000);
  context.on("page",p=>p.on("pageerror",e=>errors.push(e.message)));
  const home=origin+"/try/store/?appearance=1", page=await context.newPage();
  const sheet=page.locator("#id-appearance[open]");
  const button=name=>sheet.getByRole("button",{name,exact:true});
  const stored=()=>page.evaluate(key=>JSON.parse(localStorage.getItem(key)),appearanceKey);
  const theme=(p,id)=>p.locator('html[data-id-theme="'+id+'"]').waitFor({state:"attached"});
  const fits=async()=>assert.ok(await sheet.evaluate(node=>
    [node,node.querySelector(".ia-scroll")].every(el=>el.scrollWidth<=el.clientWidth+1)));
  const shot=async name=>{
    if (process.env.FLEET_OUTPUT_DIR) await page.screenshot({path:process.env.FLEET_OUTPUT_DIR+"/"+name+".png"});
  };

  await page.goto(home);
  await button("ID original").tap();
  await theme(page,"oled");
  assert.equal(await stored(),null);
  await fits();
  await shot("appearance-themes");
  await button("Cancel changes").tap();
  await page.locator("html:not([data-id-theme])").waitFor({state:"attached"});
  await page.evaluate(async()=>{
    const {applyNativeAppearance}=await import("/try/community/appearance.mjs");
    applyNativeAppearance({theme:"mech"});
  });
  await theme(page,"mech");
  assert.equal(await stored(),null);

  await page.goto(home);
  await button("ID original").tap();
  await button("Fonts & sizes").tap();
  await sheet.locator("#ia-body").selectOption("system");
  await sheet.locator("#ia-title").selectOption("book");
  await sheet.locator("#ia-code").selectOption("mono");
  await sheet.locator("#ia-size").press("End");
  await sheet.locator("#ia-titleScale").press("Home");
  await sheet.locator("#ia-codeScale").press("End");
  await fits();
  await shot("appearance-typography");
  await button("Save").tap();
  assert.deepEqual(await stored(),{
    theme:"oled", body:"system", title:"book", code:"mono", size:24, titleScale:80, codeScale:160,
  });
  await page.reload();
  await theme(page,"oled");
  assert.equal(await sheet.count(),0);
  const graph=await context.newPage();
  await graph.goto(origin+"/try/graph/");
  await theme(graph,"oled");
  assert.equal(await graph.locator("html").evaluate(el=>getComputedStyle(el).fontSize),"24px");
  assert.equal(await graph.locator("body").evaluate(el=>getComputedStyle(el).backgroundColor),"rgb(0, 0, 0)");
  await graph.evaluate(async()=>{
    const {applyNativeAppearance}=await import("/try/community/appearance.mjs");
    applyNativeAppearance({theme:"paper"});
  });
  await theme(graph,"oled");

  await page.goto(home);
  await button("Follow device").tap();
  await button("Save").tap();
  await theme(graph,"midnight");
  await graph.emulateMedia({colorScheme:"light"});
  await theme(graph,"sky");
  await page.goto(home);
  await button("Reset").tap();
  await button("Save").tap();
  assert.deepEqual(await stored(),defaults);
  await graph.locator("html:not([data-id-theme])").waitFor({state:"attached"});
  assert.deepEqual(errors,[]);
  console.log("Verified theme previews, type settings, native fallback, persistence, device mode and reset");
} finally {
  await browser?.close();
  await mf.dispose();
}
