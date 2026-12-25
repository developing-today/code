// Run from pkgs/id-explorer after the standalone build and the independent
// Roc pilot. Save the pilot's stdout to ../../fleet-output/routes.txt.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { chromium } from "playwright-core";

if(process.argv.length!==2) throw new Error("Unexpected argument");
const output=resolve("../../fleet-output");
const file=pathToFileURL(resolve(output,"ID-Wake-Rush.html")).href;
const routes=(await readFile(resolve(output,"routes.txt"),"utf8")).split(/\r?\n/)
  .filter(line=>line.startsWith("Rescue route "))
  .map(line=>JSON.parse(line.slice("Rescue route ".length)));
const plan=routes.find(route=>route.seed===0);
assert.equal(plan?.cmds.length,5,"Missing the independent pilot's three-stage route");
if(process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
const errors=[];
let page,phase="launch";

async function state(fields) {
  await page.waitForFunction(want=>{
    const actual=document.querySelector("#rescue")?.dataset;
    return actual && Object.entries(want).every(([k,v])=>actual[k]===String(v));
  },fields);
}
async function fits() {
  const dims=await page.evaluate(()=>[innerWidth,document.documentElement.scrollWidth]);
  assert.ok(dims[1]<=dims[0]+1,"Horizontal overflow at "+phase+" "+dims.join("/"));
}
async function capture(label) {
  await fits();
  await page.evaluate(async()=>{
    window.scrollTo(0,0);
    await document.fonts.ready;
    await new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done())));
  });
  await page.screenshot({path:resolve(output,"rescue-"+label+".png"),fullPage:true});
}
const initial={status:"playing",seed:0,stage:1,turn:0,pos:82,score:0,hull:3,fuel:23,jumps:2,total:0};
async function launch(name,width,height) {
  phase=name+" launch";
  const context=await browser.newContext({viewport:{width,height},hasTouch:true,serviceWorkers:"block"});
  await context.setOffline(true);
  context.on("request",req=>{
    const protocol=new URL(req.url()).protocol;
    if(!["file:","data:","blob:"].includes(protocol)) errors.push(name+" network request "+protocol);
  });
  page=await context.newPage();
  page.setDefaultTimeout(7500);
  page.on("pageerror",e=>errors.push(name+" "+e.message));
  page.on("websocket",()=>errors.push(name+" opened a socket in solo play"));
  await page.goto(file+"#rescue");
  await state(initial);
  await page.locator("#rescueBoard").waitFor();
  await page.waitForFunction(()=>{
    const src=document.getElementById("rescueBoard");
    if(!src.width || !src.height) return false;
    const sample=document.createElement("canvas");
    sample.width=110;sample.height=90;
    const c=sample.getContext("2d");
    c.drawImage(src,0,0,110,90);
    return new Set(new Uint32Array(c.getImageData(0,0,110,90).data.buffer)).size>32;
  });
  await capture(name);
}

async function controls() {
  phase="sound preference";
  const sound=page.locator("#soundToggle");
  const before=await sound.getAttribute("aria-pressed");
  assert.ok(["true","false"].includes(before));
  await sound.tap();
  assert.equal(await sound.getAttribute("aria-pressed"),String(before==="false"));
  await sound.tap();
  assert.equal(await sound.getAttribute("aria-pressed"),before);
  phase="field guide";
  await page.tap("#rulesOpen");
  const rules=page.locator("#rescueDialog");
  await rules.waitFor();
  await fits();
  await page.keyboard.press("Escape");
  await rules.waitFor({state:"hidden"});
  await state(initial);
}
async function typePath(path,stage,start=0) {
  await page.evaluate(()=>document.activeElement?.blur());
  for(const [i,cmd] of [...path].entries()) {
    phase="stage "+stage+" turn "+(start+i+1)+" key "+cmd;
    assert.match(cmd,/^[wasdWASD.]$/);
    await page.keyboard.press(/[A-Z]/.test(cmd)?"Shift+Key"+cmd:cmd);
    await state({stage,turn:start+i+1});
  }
}

async function phone() {
  await launch("phone",360,800);
  await controls();
  phase="tap to rescue the fox";
  const board=page.locator("#rescueBoard"), box=await board.boundingBox();
  await board.tap({position:{x:box.width*2.5/11,y:box.height*7.5/9}});
  await state({turn:3,pos:79,score:150,jumps:4,total:1});
  assert.match(await page.innerText("#rDock"),/Home.*3/);
  phase="choose a hull";
  await page.tap("#logbook");
  await page.getByRole("button",{name:"Rose",exact:true}).tap();
  await page.keyboard.press("Escape");
  phase="undo and reload";
  await page.tap("#rescueUndo");
  const prior={turn:2,pos:80,score:0,jumps:2,total:0,fuel:21};
  await state(prior);
  await page.reload();
  await state(prior);
  await page.tap("#logbook");
  assert.equal(await page.locator("#paintShop [aria-pressed=true]").getAttribute("aria-label"),"Rose");
  await page.keyboard.press("Escape");
  for(let turn=3;turn<=4;turn++) {
    await page.keyboard.press("ArrowRight");
    await state({turn,pos:78+turn});
  }
  await typePath(".".repeat(19),1,4);
  await state({status:"lost",fuel:0,hull:3});
  await fits();
  phase="restart after empty tank";
  await page.tap("#retryVoyage");
  await state(initial);
  await typePath("wwwd...",1);
  await state({status:"lost",hull:0,fuel:16});
  phase="restart after hull loss";
  await page.tap("#retryVoyage");
  await state(initial);
  await typePath("aA",1);
  await state({pos:79,jumps:3,total:1,score:150,fuel:21});
  phase="open the original ocean";
  await page.tap("#toOcean");
  await page.locator("#sea").waitFor();
  await fits();
  await page.context().close();
  console.log("Rescue phone passed offline launch, controls, tap course, undo, reload, arrow steering, both losses, restart, jump and ocean");
}

async function desktop() {
  await launch("desktop",1280,840);
  for(let stage=1;stage<=3;stage++) {
    const index=(stage-1)*2;
    await typePath(plan.cmds[index],stage);
    if(stage<3) {
      phase="upgrade after stage "+stage;
      await state({status:"upgrade",stage});
      if(stage===1) {
        await state({total:3});
        await capture("upgrade");
      }
      const perk=plan.cmds[index+1];
      assert.ok(["tank","armor","jets"].includes(perk));
      await page.click('[data-upgrade="'+perk+'"]');
      await state({status:"playing",stage:stage+1,turn:0});
      if(stage===1) {
        phase="strand the boat and retry bay two";
        const dock=await page.locator("#rescue").evaluate(el=>({...el.dataset}));
        await typePath(".".repeat(Number(dock.fuel)),2);
        await state({status:"lost",fuel:0});
        await page.click("#retryBay");
        await state(dock);
      }
    }
  }
  phase="campaign victory";
  await state({status:"won",stage:3,total:plan.total,score:plan.score});
  await capture("victory");
  phase="copy a challenge";
  await page.evaluate(()=>Object.defineProperty(navigator,"clipboard",{value:{writeText:s=>window.lastCode=s}}));
  await page.click("#copyRun");
  const code=await page.evaluate(()=>window.lastCode);
  const tokens=plan.cmds.flatMap((s,i)=>i%2?[s]:[...s]);
  assert.equal(code,"LR1 0 "+tokens.join(" "));
  phase="next chart";
  await page.click("#nextVoyage");
  await state({status:"playing",stage:1,turn:0,seed:1,total:0,score:0});
  await fits();
  phase="compare a rival";
  await page.click("#logbook");
  await page.fill("#opponent","LR1 0 a A");
  await page.click("#startRace");
  assert.match(await page.innerText("#raceNote"),/completed/);
  await page.fill("#opponent",code);
  await page.click("#startRace");
  assert.ok((await page.innerText("#raceNote")).includes(String(plan.score)));
  await page.click("#startRace");
  await state(initial);
  await page.reload();
  await state(initial);
  assert.match(await page.innerText("#rBest"),/Rival/);
  await page.tap('[data-sail="a"]');
  await page.tap("#rJump");
  await page.tap('[data-sail="a"]');
  await state({pos:79,jumps:3,total:1,score:150,fuel:21});
  await page.tap('[data-find="rabbit"]');
  await page.waitForFunction(()=>Number(document.querySelector("#rescue").dataset.turn)>2);
  await page.keyboard.press("Escape");
  await fits();
  console.log("Rescue challenge passed replay validation, rival reload, directional jump and crew navigation");
  for(let i=0;i<6;i++) {
    const seed=i;
    phase="race captains on chart "+seed;
    await page.click("#logbook");
    await page.click("#scout");
    assert.ok((await page.innerText("#raceNote")).includes(String(routes[seed].score)));
    await page.click("#ace");
    assert.match(await page.innerText("#raceNote"),/3760/);
    if(!seed) {
      await capture("captains");
      await page.click("#startRace");
      await state(initial);
      assert.match(await page.innerText("#rBest"),/Rival 3760/);
      await page.click("#logbook");
    }
    await page.click("#changeChart");
    await page.click("#changeChart");
    await state({seed:(seed+1)%6,turn:0,score:0});
  }
  console.log("Rescue verified 12 rival replays, hull selection, home cost and a mid-run bay retry");
  console.log("Rescue desktop passed all three stages, upgrades, victory and next seed",plan.total,"rescued,",plan.score,"points");
}
try {
  await phone();
  await desktop();
  assert.deepEqual(errors,[]);
} catch(error) {
  console.error("Rescue browser failure",phase,errors);
  if(page && !page.isClosed()) {
    console.error(await page.locator("#rescue").evaluate(el=>({...el.dataset})).catch(()=>null));
    await capture("failure").catch(()=>{});
  }
  throw error;
} finally {
  await browser.close();
}
