// Run on the staged Player with a real CHIP-8 web guest and Chromium.
// All save fixtures and requests are local to these browser contexts.
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {chromium} from "playwright-core";
import {WebWasmApp} from "../../id/examples/roc-web-wasm/web/runtime.mjs";
const origin="https://id.test";
// A normal local session owns a device slot. The offline edition skips it.
const path="/try/player/?app=chip8";
const key="id-activity/v1/chip8";
const mime={html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const bytes=await readFile("built/try/player/apps/chip8-web.wasm");
const guest=await WebWasmApp.instantiate(bytes,0n);
guest.update(1,"sample");
guest.update(1,"step");
const modern=guest.snapshot();
const legacy=modern.replace('{"v_ver":2,','{"v_ver":1,').replace(/,"cart_id":""[^}]*?(?=\}|,"chal_phase":)/,"");
const legacyInfo=JSON.parse(legacy);
assert.equal(legacyInfo.v_ver,1);
assert.equal(Object.hasOwn(legacyInfo,"cart_id"),false);
const envelope=state=>JSON.stringify({format:"id.activity/v1",id:"chip8",version:"0.1.0",state,player:1,seats:[1],alarms:[]});
if(process.env.ID_BROWSER_FONTS)process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
async function setup(initial,width) {
  const page=await browser.newPage({viewport:{width,height:800},hasTouch:width<500,serviceWorkers:"block"});
  page.setDefaultTimeout(11000);
  await page.addInitScript(({key,initial})=>{
    if(!sessionStorage.getItem("fixture-seeded")) {
      if(initial!==null)localStorage.setItem(key,initial);
      sessionStorage.setItem("fixture-seeded","yes");
    }
  },{key,initial});
  await page.route("**/*",async route=>{
    const r=route.request(),u=new URL(r.url());
    if(r.method()!=="GET"||u.origin!==origin||!u.pathname.startsWith("/try/"))return route.abort();
    const file="built"+u.pathname+(u.pathname.endsWith("/")?"index.html":"");
    const type=mime[file.split(".").at(-1)];
    if(!type)return route.abort();
    try{await route.fulfill({body:await readFile(file),contentType:type});}
    catch(e){if(e.code!=="ENOENT")throw e;await route.abort();}
  });
  await page.goto(origin+path);
  await page.waitForSelector('body[data-state="ready"]');
  return page;
}
const getStored=page=>page.evaluate(key=>localStorage.getItem(key),key);
const getState=page=>page.locator("#records").textContent().then(JSON.parse);
async function loadRom(page,hex) {
  const input=page.getByRole("textbox",{name:"CHIP-8 ROM hex bytes"});
  if(!await input.isVisible()&&await page.locator("#cabinet-tools").isVisible())await page.locator("#cabinet-tools").click();
  await input.fill(hex);
  await page.getByRole("button",{name:"Load ROM",exact:true}).click();
}
try {
  const original=envelope(legacy);
  const page=await setup(original,390);
  await page.waitForSelector('#activity[data-recovered]',{state:"attached"});
  assert.equal((await getState(page)).pc,legacyInfo.pc);
  assert.equal((await getState(page)).cycles,legacyInfo.cycles);
  assert.equal(await getStored(page),original);
  await loadRom(page,"not hex");
  assert.match(await page.locator("#chip8-rom-error").textContent(),/hexadecimal/);
  assert.equal(await getStored(page),original);
  await loadRom(page,"F00A 1202");
  await page.getByRole("button",{name:"Step",exact:true}).click();
  await page.getByRole("button",{name:"Hex key 5",exact:true}).click();
  await page.waitForFunction(key=>{
    const v=localStorage.getItem(key);
    if(!v || v[0]!=="{")return false;
    const state=JSON.parse(JSON.parse(v).state);
    return state.cart_rom.toUpperCase()==="F00A1202"&&state.cycles===2;
  },key);
  const saved=await getStored(page);
  const before=JSON.parse(JSON.parse(saved).state);
  await page.reload();
  await page.waitForSelector('#activity[data-recovered]',{state:"attached"});
  assert.equal((await getState(page)).pc,before.pc);
  assert.equal((await getState(page)).cycles,before.cycles);
  assert.equal(await getStored(page),saved);
  await page.close();
  const incompatible=envelope(legacy.replace(/"pc":\d+/,'"pc":999999'));
  const blocked=await setup(incompatible,1200);
  await blocked.waitForFunction(()=>!document.querySelector("#activity-original").hidden);
  await loadRom(blocked,"F00A1202");
  await blocked.waitForFunction(()=>document.querySelector("#activity").textContent.includes("Previous save needs recovery"));
  assert.equal(await getStored(blocked),incompatible);
  await blocked.locator("#recovery summary").click();
  await Promise.all([
    blocked.waitForURL(url=>/^chip8-recovery-[a-f0-9]{32}$/.test(url.searchParams.get("local") ?? "")),
    blocked.getByRole("button",{name:"Start separate local session",exact:true}).click(),
  ]);
  await blocked.waitForSelector('body[data-state="ready"]');
  await loadRom(blocked,"F00A1202");
  await blocked.getByRole("button",{name:"Step",exact:true}).click();
  await blocked.getByRole("button",{name:"Hex key 5",exact:true}).click();
  await blocked.waitForFunction(mainKey=>Object.keys(localStorage).some(k=>{
    if(!k.startsWith(mainKey+"/"))return false;
    const state=JSON.parse(JSON.parse(localStorage.getItem(k)).state);
    return state.cart_rom.toUpperCase()==="F00A1202"&&state.cycles===2;
  }),key);
  assert.equal(await getStored(blocked),incompatible);
  await blocked.reload();
  await blocked.waitForSelector('#activity[data-recovered]',{state:"attached"});
  assert.equal((await getState(blocked)).cycles,2);
  assert.equal(await getStored(blocked),incompatible);
  await blocked.locator("#recovery summary").click();
  await Promise.all([
    blocked.waitForURL(url=>!url.searchParams.has("local")),
    blocked.getByRole("link",{name:"Return to the original session",exact:true}).click(),
  ]);
  await blocked.waitForFunction(()=>!document.querySelector("#activity-original").hidden);
  assert.equal(await getStored(blocked),incompatible);
  await blocked.close();
  console.log("CHIP8_SEPARATE_SESSION_OK");
  console.log("CHIP8_ACTIVITY_BROWSER_OK");
}finally{await browser.close();}
