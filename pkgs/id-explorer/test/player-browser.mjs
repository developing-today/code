// Run on Fleet after build-starter.sh, using starter-tools.nix with browser=true.
// Oracle: all packaged Roc apps have one staged module and a real browser view.
// Interactions are checked against the apps' own documented fixture results.
import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { chromium } from "playwright-core";
import { portable } from "../player/saves.mjs";
import { starterResponse } from "../src/starter.ts";

import {classics} from "../player/club/classics.mjs";
import {checkGarden} from "./garden-browser.mjs";
import {checkMotion} from "./motion-browser.mjs";
import {checkTap} from "./tap-browser.mjs";
import {checkChecker} from "./checker-browser.mjs";
import {checkParlor} from "./parlor-browser.mjs";
import {checkRetro} from "./retro-browser.mjs";
import {checkPair} from "./pair-browser.mjs";
import {checkDockyard} from "./dockyard-browser.mjs";
import {checkOrchard} from "./orchard-browser.mjs";
import {checkCrestTricks} from "./crest-tricks-browser.mjs";
import {checkIceCrown} from "./ice-crown-browser.mjs";
import {midway} from "../../id/examples/roc-web-wasm/web/midway.mjs";

// Optional --midway runs the same tests against the focused staging tree.
const focused = process.argv[2] === "--midway";
const narrow = process.argv[2] === "--narrow";
if (process.argv.length !== (focused || narrow ? 3 : 2)) {
  throw new Error("usage: player-browser.mjs [--midway | --narrow]");
}
const root = focused ? process.env.MIDWAY_STAGE : "built";
const base = "https://id.test/try/player/";
const dir = root+"/try/player";
const catalog = JSON.parse(await readFile(dir+"/catalog.json","utf8"));
const expected = JSON.parse(await readFile("src/packaged.json","utf8")).filter(x=>!x.service && (!focused || midway.has(x.id)||classics.has(x.id)||x.id==="copper-current"));
assert.ok(expected.length);
assert.deepEqual(catalog.map(x=>x.id).sort(), expected.map(x=>x.id).sort());
assert.deepEqual((await readdir(dir+"/apps")).filter(x=>x.endsWith(".wasm")).sort(),
  expected.map(x=>x.id+"-web.wasm").sort());
const assets = {
  async fetch(req) {
    assert.ok(req.url.startsWith(base) || ["target","portraits"].some(name=>req.url===new URL("../community/"+name+".mjs",base).href),req.url);
    const path = new URL(req.url).pathname;
    const file = root + (path.endsWith("/") ? path+"index.html" : path);
    const mime = {html:"text/html",mjs:"text/javascript",css:"text/css",wasm:"application/wasm",json:"application/json"};
    return new Response(await readFile(file),{headers:{"content-type":mime[file.split(".").pop()]}});
  },
};

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
async function exercise() {
  const page = await browser.newPage({hasTouch:true,viewport:{width:360,height:820}});
  page.setDefaultTimeout(8000);
  const requests = [], errors = [];
  page.on("pageerror",err=>errors.push(err.message));
  await page.route("**/*",async route=>{
    const url = route.request().url();
    try {
      if (url.endsWith(".wasm")) requests.push(url);
      const res = await starterResponse(new Request(url),assets);
      await route.fulfill({status:res.status,headers:Object.fromEntries(res.headers),body:Buffer.from(await res.arrayBuffer())});
    } catch(error) {
      errors.push(url+" · "+error.message);
      await route.abort();
    }
  });
  const records = async()=>JSON.parse(await page.textContent("#records"));
  const command = async text=>{
    await page.fill("#command",text);
    await page.press("#command","Enter");
  };
  await checkDockyard(page, base);
  await checkOrchard(page, base);
  await checkCrestTricks(page, base);
  await checkIceCrown(page, base);
  await page.setViewportSize({width:360,height:820});
  // Each scenario below starts with a fresh position, retaining the
  // independent manual checkpoints. checkpoint-browser covers auto-resume.
  await page.addInitScript(()=>{
    const id = new URL(location.href).searchParams.get("app");
    if (id) {
      const seed = new URL(location.href).searchParams.get("seed");
      const suffix = seed===null ? "" : "/local.deal-"+seed;
      localStorage.removeItem("id-activity/v1/"+id+suffix);
    }
  });
  async function open(id) {
    requests.length = 0;
    await page.goto(base+"?app="+encodeURIComponent(id));
    await page.waitForSelector("body[data-state]");
    const state = await page.getAttribute("body","data-state");
    assert.equal(state,"ready",id+" · "+await page.textContent("#status"));
    assert.deepEqual(requests,[base+"apps/"+id+"-web.wasm"]);
    assert.equal(await page.textContent("#title"),expected.find(x=>x.id===id).title,id);
    assert.ok(await page.locator("#surface > *").count(),id+" empty surface");
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth),id+" viewport overflow");
    assert.deepEqual(errors,[],id+" browser errors: "+errors.join(", "));
  }
  if (narrow) {
    try {
      await page.setViewportSize({width:390,height:844});
      const failures = [];
      for (const id of ["bricks","chess"]) {
        await open(id);
        const controls = await page.locator("button,input:not([type=hidden]),textarea,select,summary").evaluateAll(nodes =>
          nodes.filter(node => node.checkVisibility({checkVisibilityCSS:true}) && !node.matches(":disabled"))
            .map(node => {
              const bounds = node.getBoundingClientRect();
              return {name:node.id || node.textContent.trim().slice(0,30) || node.localName,width:bounds.width,height:bounds.height};
            }),
        );
        assert.ok(controls.length > 4, id + " needs actual visible touch controls");
        if (id === "chess") {
          assert.equal(await page.locator(".tabletop.chess button.sq").count(),64);
          assert.ok(await page.locator("#surface").evaluate(surface => {
            const pane = surface.getBoundingClientRect();
            const board = surface.querySelector(".tabletop.chess").getBoundingClientRect();
            return board.left >= pane.left && board.right <= pane.right;
          }), "chess board fits inside the play surface");
        }
        const small = controls.filter(({width,height}) => width < 44 || height < 44);
        if (small.length) failures.push({id,small});
        else console.log("PLAYER_NARROW_TOUCH_OK",id,390,controls.length);
      }
      assert.deepEqual(failures,[],"visible touch controls smaller than 44×44 CSS px");
    } finally {
      await page.close();
    }
    return;
  }
  for (const {id} of expected) {
    await open(id);
    if(id==="cloud-cobbler") {
      const sky=page.locator("#surface > svg.sky-scene");
      assert.ok(await sky.locator("path").count()>6);
      await page.tap("#graphics");
      assert.equal(await sky.count(),0);
      await page.tap("#graphics");
      assert.equal(await sky.count(),1);
    } else if(classics.has(id)){
      if (await page.isVisible("#board-style")) {
        const start=await records();
        assert.equal(await page.locator(".tabletop").count(),1);
        await page.tap("#board-style");
        assert.deepEqual(await records(),start);
      }
      const art=page.locator("#surface > .atlas-art");
      assert.equal(await art.count(),1,id+" illustrated board");
      assert.ok(await art.evaluate(canvas=>new Set(new Uint32Array(canvas.getContext("2d").getImageData(0,0,canvas.width,canvas.height).data.buffer)).size>5),id+" art has detail");
      await page.tap("#graphics");
      assert.equal(await art.count(),0,id+" original view");
      await page.tap("#graphics");
      assert.equal(await art.count(),1);
    }
    assert.equal(await page.isVisible("#copies"),portable.has(id),id+" save controls");
    if (portable.has(id)) {
      await page.tap("#copies summary");
      await page.tap("#copy-save");
      await page.waitForFunction(()=>document.querySelector("#copy-status").textContent);
      assert.match(await page.textContent("#copy-status"),/Saved in this browser/,id+" save");
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth),id+" save overflow");
      page.once("dialog",dialog=>dialog.accept());
      await page.tap("#copy-clear");
      await page.waitForSelector("#copy-load:disabled",{state:"attached"});
    }
    console.log("Ready",id,await page.getAttribute("#surface","data-kind"));
  }
  // The gallery is a catalog of opening views. Changing categories must
  // not instantiate a collection of WASM modules in a mobile browser.
  requests.length=0;
  await page.goto(base+"?app=midway");
  await page.waitForSelector('body[data-state="library"]');
  assert.deepEqual(requests,[]);
  assert.deepEqual(errors,[]);
  assert.equal(await page.locator(".shelf-card canvas").count(),midway.size+classics.size+1);
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await page.tap(".shelf-invites");
  assert.equal(await page.locator(".shelf-card:visible").count(),55);
  assert.equal(await page.locator('.shelf-card:visible[data-game="slipstream-sleds"]').count(),1);
  await page.tap(".shelf-invites");
  await page.tap(".shelf-four");
  assert.equal(await page.locator(".shelf-card:visible").count(),12);
  await page.tap(".shelf-four");
  await page.fill(".shelf-search","slipstream sleds");
  assert.equal(await page.locator('.shelf-card:visible[data-game="slipstream-sleds"]').count(),1);
  await page.tap('.shelf-card[data-game="slipstream-sleds"]');
  await page.waitForSelector('body[data-state="ready"][data-midway="slipstream-sleds"]');
  assert.deepEqual(requests,[base+"apps/slipstream-sleds-web.wasm"]);
  await page.tap('#keys [data-key="a"]');
  await page.tap("#save");
  await page.tap('#keys [data-key="k"]');
  await page.tap("#resume");
  assert.equal((await records()).round,0);
  requests.length=0;
  await page.tap("#browse");
  await page.tap('.shelf-tabs [data-family="boards"]');
  await page.tap(".shelf-duo");
  assert.ok(await page.locator(".shelf-card:visible").count()>=4);
  await page.fill(".shelf-search","lantern boxes");
  assert.equal(await page.locator(".shelf-card:visible").count(),1);
  await page.tap('.shelf-card[data-game="lantern-boxes"]');
  await page.waitForSelector('body[data-state="ready"][data-midway="lantern-boxes"]');
  assert.deepEqual(requests,[base+"apps/lantern-boxes-web.wasm"]);
  await page.tap('#keys [data-key="x"]');
  const positionBeforeBrowse=await records();
  await page.tap("#browse");
  await page.tap('#game-dialog .shelf-return');
  assert.deepEqual(await records(),positionBeforeBrowse);
  await open("shutter-nine");
  const roll = async()=>{
    await page.tap('#keys [data-key="x"]');
    return [await page.textContent("#surface"),await records()];
  };
  const link=await page.inputValue("#deal-url");
  const firstRoll=await roll();
  await page.goto(link);
  await page.waitForSelector('body[data-state="ready"]');
  assert.deepEqual(await roll(),firstRoll);
  // Oracle: two unrelated deals survive a cold reload. A damaged slot
  // cannot reset the live table or change its starting deal.
  const checkpoint = async button=>{
    await page.tap(button);
    await page.waitForSelector("#slot:enabled");
  };
  await checkpoint("#save");
  await page.goto(base+"?app=shutter-nine&seed=4321");
  await page.waitForSelector('body[data-state="ready"]');
  const secondDeal = await page.inputValue("#deal-url");
  const secondRoll = await roll();
  await page.selectOption("#slot","B");
  await checkpoint("#save");
  await open("shutter-nine");
  await checkpoint("#resume");
  assert.equal(await page.inputValue("#deal-url"),link);
  assert.deepEqual(await records(),firstRoll[1]);
  await page.selectOption("#slot","B");
  await checkpoint("#resume");
  assert.equal(await page.inputValue("#deal-url"),secondDeal);
  assert.deepEqual(await records(),secondRoll[1]);
  await page.evaluate(()=>{
    const b = Object.keys(localStorage).find(k=>k.startsWith("id-midway/v2/shutter-nine/") && k.endsWith("/B"));
    localStorage.setItem(b,JSON.stringify({state:"bad",seed:"999"}));
  });
  await checkpoint("#resume");
  assert.match(await page.textContent("#status"),/unchanged/);
  assert.equal(await page.inputValue("#deal-url"),secondDeal);
  assert.deepEqual(await records(),secondRoll[1]);

  // Oracle: the pad and board fit side by side in landscape. A real
  // captured pointer moves the cursor, then releases without a final click.
  await open("delta-works");
  await page.setViewportSize({width:760,height:360});
  await page.tap("#focus-game");
  const bounds = await page.locator("#keys").boundingBox();
  const board = await page.locator("#surface").boundingBox();
  assert.ok(bounds.x>board.x+board.width && bounds.y+bounds.height<=360);
  const right = page.locator('#keys [data-key="d"]');
  const box = await right.boundingBox();
  const beforeHold = await records();
  await page.mouse.move(box.x+box.width/2,box.y+box.height/2);
  await page.mouse.down();
  const once = await records();
  assert.notDeepEqual(once,beforeHold);
  await page.waitForFunction(value=>document.getElementById("records").textContent!==value,await page.textContent("#records"));
  await page.mouse.up();
  const stopped = await records();
  await page.waitForTimeout(380);
  assert.deepEqual(await records(),stopped);
  await page.tap("#focus-game");
  await page.setViewportSize({width:360,height:820});
  console.log("Verified independent checkpoints, deal replay and held controls");
  // Oracle: the actual 360px touch pad must change the guest's view.
  // No wall-clock assumptions about how far a timed game has progressed.
  for (const [id,key] of Object.entries({
    ...Object.fromEntries([...midway].filter(([,g])=>g.playhouse).map(([key])=>[key,"v"])),
    "morris-mill":"x",
    "pebble-sow":"x",
    "lantern-boxes":"x",
    "crown-crossing":"x",
    "orchard-eights":"d",
    "pyramid-sun":"d",
    "pairs-parlor":"d",
    "crest-tricks":"d",
    "shutter-nine":"d",
    "pig-picnic":"x",
    "summit-dice":"a",
    "fleet-five":"d",
    "velvet-twenty-one":"x",
    "moon-wheel":"d",
    "twin-banco":"d",
    "gilded-draw":"x",
    "honey-run":"w",
    "pinwheel-pier":"s",
    "rain-diver":"s",
    "paper-comet":"d",
    "crank-castle":"a",
    "glimmer-otter":"d",
    "night-ferryman":"x","dockyard-dash":"launch","glass-orchard":"x",
    "tidal-abbey":"d","delta-works":"d","cistern-keep":"d",
    "cairn":"z","tide-lines":"x","prism-quay":"x","faultline":"d",
    "emberhold":"d","bellhop-peak":"a","switchback":"w",
    "lantern-karts":"w","drift-salvage":"d",
  })) {
    await open(id);
    const surface = page.locator("#surface");
    const before = await surface.textContent();
    assert.ok(await surface.locator(".midway-title").count(),id+" title");
    const canvas = surface.locator("canvas.midway-scene");
    // A real drawing must include foreground, terrain and contrasting cues.
    const pixels = await canvas.evaluate(el=>{
      const ctx = el.getContext("2d");
      return new Set(new Uint32Array(ctx.getImageData(0,0,el.width,el.height).data.buffer)).size;
    });
    assert.ok(pixels>5,id+" blank or flat scene");
    await page.tap("#graphics");
    assert.equal(await surface.textContent(),before,id+" text differs from accessible board");
    assert.equal(await canvas.count(),0);
    assert.ok(await surface.evaluate(el=>el.scrollWidth <= el.clientWidth+1),id+" text scroll");
    await page.tap("#graphics");
    assert.equal(await canvas.count(),1);
    await page.tap('#keys [data-key="'+key+'"]');
    await page.waitForFunction(text=>document.querySelector("#surface").textContent !== text,before);
    assert.equal((await records()).app_result.app_id,id);
    assert.ok(await surface.evaluate(el=>el.scrollWidth <= el.clientWidth+1), id+" horizontal scrolling");
    assert.ok(await page.locator(["dockyard-dash","ice-crown","lantern-karts"].includes(id) ? "#keys button:visible" : "#keys button").evaluateAll(nodes=>nodes.every(n=>n.offsetHeight>=44)),id);
    if (id==="honey-run") {
      // The first direction above activates the guest's clock.
      const tick = page.locator('#keys [data-key="tick"]');
      const hint = page.locator('#keys [data-key="h"]');
      assert.ok(await tick.isDisabled());
      assert.match(await hint.innerText(), /−10 pts/);
      await page.tap("#pause");
      const beforeHint = await records();
      await hint.tap();
      assert.equal((await records()).hints, beforeHint.hints + 1);
      assert.equal((await records()).ticks, beforeHint.ticks);
      await tick.tap();
      assert.equal((await records()).ticks, beforeHint.ticks + 1);
      assert.equal(await page.textContent("#pause"), "Resume");
      await surface.focus();
      await page.keyboard.press("h");
      assert.equal((await records()).hints, beforeHint.hints + 2);
      await page.tap("#pause");
      assert.ok(await tick.isDisabled());
    }
    if (id==="window-tax") {
      const level=page.locator('#keys button[data-key="v"]');
      assert.equal(await level.count(),1);
      assert.ok(await level.isVisible() && await level.isEnabled());
      assert.equal(await level.getAttribute("aria-keyshortcuts"),"v");
      assert.equal((await records()).difficulty,3); // The loop tapped V once from Normal.
      await page.tap('#keys [data-key="d"]'); // Moving alone locks Level, even before a mark.
      assert.ok(await level.isDisabled());
      await page.keyboard.press("v");
      assert.equal((await records()).difficulty,3);
      await page.tap("#restart");
      await page.waitForSelector('#keys [data-key="v"]:enabled');
      assert.equal((await records()).difficulty,2);
    }
    console.log("Midway touch OK",id);
  }
  await open("copper-current");
  await page.tap('#surface .sem-button[data-action="switch"]');
  for (let step = 0; step < 4; step++) {
    await page.tap('#surface .sem-button[data-action="step"]');
  }
  const copperResult = await records();
  assert.equal(copperResult.position,4);
  assert.equal(copperResult.route,"bonus");
  assert.equal(copperResult.bonus,true);
  assert.equal(copperResult.app_result.app_id,"copper-current");
  assert.equal(copperResult.app_result.outcome,"bonus");
  assert.ok(await page.locator('#surface .sem-button').evaluateAll(nodes=>nodes.every(n=>n.offsetHeight>=44)),"Copper Current touch targets are at least 44px tall");
  assert.ok(await page.locator("#surface").evaluate(el=>el.scrollWidth<=el.clientWidth+1),"Copper Current has no horizontal scrolling");
  console.log("Copper Current 360px touch OK");
  // Exercise each new table with the real touch controls. First keep all
  // four seats human to distinguish the first handoff from CPU activity.
  for (const [id,moves] of [["domino-docks","dswax"],["ice-crown","dax"],
                             ["vault-dice","xdzwsf"],["brass-darts","dawsxxx"]]) {
    await open(id);
    for (const key of "uuu"+moves) await page.tap('#keys [data-key="'+key+'"]');
    const r=await records();
    assert.equal(r.humans,4,id);
    assert.equal(r.seat,2,id+" handoff");
    assert.equal(r.cpu,false,id);
    await checkpoint("#save");
    await page.tap('#keys [data-key="x"]');
    await checkpoint("#resume");
    assert.deepEqual(await records(),r,id+" round-trip");
    console.log("Touch handoff and resume",id);
  }
  // Oracles: a complete four-seat match credits each individual, a saved
  // game round-trips, only an explicit action can publish, and the next
  // compatible board shares both appearance and identity.
  await open("quarry-four");
  const press=key=>page.tap('#keys [data-key="'+key+'"]');
  await page.tap("#scorebook summary");
  await page.selectOption('[aria-label="Tile set"]',"mint");
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await page.tap("#scorebook summary");
  for(const key of "uuu") await press(key);
  assert.equal((await records()).humans,4);
  await checkpoint("#save");
  await press("x");
  assert.equal((await records()).turns,1);
  await checkpoint("#resume");
  assert.equal((await records()).turns,0);
  for(const key of "xdxddxdddx".repeat(3)+"x") await press(key);
  assert.equal((await records()).app_result.outcome,"p1");
  assert.equal(await page.locator("#scorebook li").count(),4);
  assert.match(await page.locator("#scorebook li").first().textContent(),/Seat 1136/);
  await open("compass-flip");
  assert.equal(await page.inputValue('[aria-label="Tile set"]'),"mint");
  assert.equal(await page.locator('[aria-label="Avatar for P1"]').count(),0);
  assert.equal(await page.locator("#scorebook li").count(),0);
  await open("quarry-four");
  assert.equal(await page.locator("#scorebook li").count(),4);
  await press("x");
  await page.waitForFunction(()=>JSON.parse(document.getElementById("records").textContent).turns===4);
  assert.equal((await records()).seat,1);
  assert.equal((await records()).cpu,false);
  assert.equal(await page.locator("#scorebook a").count(),0);
  await open("euchre-table");
  const euchreKey = key => page.locator(`#keys [data-key="${key}"]`);
  assert.ok(await euchreKey("c").isHidden());
  assert.ok(await euchreKey("w").isDisabled());
  await press("h");
  assert.equal((await records()).assists,1);
  assert.equal(await euchreKey("h").textContent(),"Hide hint (free)");
  await press("h");
  assert.equal((await records()).assists,1);
  await press("b");
  assert.equal((await records()).assists,2);
  await page.waitForFunction(()=>!JSON.parse(document.getElementById("records").textContent).cpu);
  await press("w");
  assert.equal((await records()).undos,1);
  assert.equal((await records()).assists,2);
  await press("reset");
  await press("u");
  assert.ok(await euchreKey("h").isHidden());
  assert.ok(await euchreKey("b").isHidden());
  assert.equal(await euchreKey("x").textContent(),"Reveal");
  await press("u");
  await press("u");
  for (const key of "xzxzxzxz") await press(key);
  assert.equal((await records()).stage,"name");
  assert.match(await page.textContent("#surface"),/Hand -/);
  assert.deepEqual(errors,[]);
  console.log("Four-seat match, checkpoint, hands, persistent scores, avatars and automatic CPUs OK");

  // Drive the hosted controls with a deterministic board. The companion
  // Worker tests exercise the database and signed-in session separately.
  const leagueCalls=[];
  const rival={name:"Fern",avatar:"p2:test",id:"u-"+"e".repeat(64)};
  const viewer="u-"+"a".repeat(64);
  const league={profile:{id:viewer,name:"Quill",avatar:"p2:viewer"},following:[],rows:[{...rival,score:140,rank:1}],best:136,viewer,selfReported:true};
  await page.route("**/try/player/profile",route=>route.fulfill({json:{id:viewer,name:"Quill"}}));
  await page.route("**/try/league/api?*",async route=>{
    const req=route.request(), params=new URL(req.url()).searchParams;
    const data=req.postDataJSON();
    leagueCalls.push([params.get("game"),params.get("difficulty"),data]);
    if (data?.action==="follow") league.following=data.follow?[rival]:[];
    if (data?.action==="withdraw") Object.assign(league,{best:null,profile:null,following:[]});
    await route.fulfill({json:league});
  });
  await page.route(base+"?app=quarry-four",async route=>{
    const html=await readFile(dir+"/index.html","utf8");
    await route.fulfill({contentType:"text/html",body:html.replace("<body>",'<body data-league="1">')});
  });
  await open("quarry-four");
  await page.tap("#scorebook summary");
  assert.equal(leagueCalls.length,0);
  const leagueTap=name=>page.getByRole("button",{name,exact:true}).tap();
  await leagueTap("Public standings");
  await page.getByText(/Signed in as Quill/).waitFor();
  await leagueTap("Follow Fern");
  await leagueTap("Following");
  await page.getByText(/Following \+ you/).waitFor();
  await leagueTap("Unfollow Fern");
  page.once("dialog",dialog=>dialog.accept());
  await leagueTap("Withdraw profile");
  await page.getByText(/Runs sync automatically under your Launchpad profile/).waitFor();
  assert.equal(leagueCalls.length,5);
  assert.ok(leagueCalls.every(([game,level])=>game==="quarry-four" && level==="2"));
  assert.deepEqual(leagueCalls.filter(row=>row[2]).map(row=>row[2]),[
    {action:"follow",id:rival.id,follow:true},
    {action:"follow",id:rival.id,follow:false},
    {action:"withdraw"},
  ]);
  console.log("Automatic leaderboard, following and withdrawal UI OK");

  // Tap a cell on the illustrated board. The guest must receive the
  // same cursor moves as a keyboard player, without spending a turn.
  for (const id of ["glass-orchard","delta-works","prism-quay","cistern-keep","tide-lines","cairn"]) {
    await open(id);
    const canvas = page.locator(".midway-scene.selectable");
    const text = ()=>page.textContent("#surface");
    const origin = await text();
    const position = await canvas.evaluate(el=>{
      const r=el.getBoundingClientRect();
      const scale=Math.min(r.width/el.width,r.height/el.height);
      return {x:r.width/2+scale*el.width*0.17,y:r.height/2+scale*el.height*0.17};
    });
    await canvas.tap({position});
    assert.notEqual(await text(),origin,id+" tap");
    assert.equal(await page.evaluate(()=>document.activeElement.id),"surface");
  }
  await open("loomdeep");
  const loomPixels = await page.locator(".ld-cave").evaluate(el=>{
    const ctx = el.getContext("2d");
    return new Set(new Uint32Array(ctx.getImageData(0,0,el.width,el.height).data.buffer)).size;
  });
  assert.ok(loomPixels > 5);
  const original = await records();
  await page.tap("#graphics");
  assert.ok((await page.textContent("#surface")).includes(original.moss.plan));
  assert.deepEqual(await records(),original);
  await page.tap("#graphics");
  assert.ok(await page.locator("#surface").evaluate(el=>el.scrollWidth<=el.clientWidth+1));
  // Oracle: a phone can install a whole program, pick a slot, play
  // both seats and restore the pending shorter-of-two-orders decision.
  for (const invalid of ["F","R","MMFFGJMMFFGJF","MMFFGJMMFFG!"]) {
    await command(invalid);
    assert.equal(await page.locator("#command").evaluate(input=>input.validity.valid),false);
    assert.deepEqual(await records(),original);
  }
  await command("mmffgjmmffgj");
  assert.equal((await records()).moss.plan,"MMFFGJMMFFGJ");
  await page.locator("button.ld-cell").nth(9).tap();
  assert.equal((await records()).moss.cursor,9);
  await page.selectOption("#seat","2");
  await page.tap('#keys [data-key=p]');
  await page.tap('#keys [data-key=z]');
  assert.equal((await records()).iris.ready,12);
  await page.tap("#save");
  await page.selectOption("#seat","1");
  await page.tap('#keys [data-key=x]');
  assert.equal((await records()).day,1);
  await checkpoint("#resume");
  assert.equal((await records()).iris.ready,12);
  await page.tap('#keys [data-key=z]');
  assert.equal((await records()).day,12);
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth));
  await open("delta-works");
  const map = async()=>page.locator(".midway-scene").evaluate(el=>el.toDataURL());
  const initialMap = await map();
  await page.tap('[data-key="d"]');
  assert.notEqual(await map(),initialMap);
  await page.tap('[data-key="a"]');
  assert.equal(await map(),initialMap);
  await open("faultline");
  const faultButton = name => page.locator("#keys").getByRole("button",{name,exact:true});
  await faultButton("Reset").tap();
  assert.equal(await faultButton("Next").count(),0);
  await page.keyboard.press("ArrowRight");
  assert.equal((await records()).air,72);
  await faultButton("Brace").tap();
  assert.equal((await records()).braces,2);
  await faultButton("Undo").tap();
  assert.equal((await records()).braces,3);
  await faultButton("Hint").tap();
  assert.equal((await records()).hints,1);
  await faultButton("Reset").tap();
  for (const key of ["s","s",...Array(11).fill("x")]) await page.keyboard.press(key);
  assert.equal((await records()).app_result.outcome,"crushed");
  await faultButton("Next").tap();
  assert.equal((await records()).turns,0);
  assert.equal(await faultButton("Next").count(),0);

  await open("glass-orchard");
  await command("1x0");
  await command("2z0");
  await command("1x0");
  assert.equal((await records()).plays,2);
  for (const game of ["tide-lines","glass-orchard"]) {
    await open(game);
    await page.tap('#keys [data-key=p]');
    await page.selectOption("#seat","2");
    await page.tap('#keys [data-key=p]');
    await page.tap('#keys [data-key=x]');
    assert.equal((await records()).plays,0);
    await page.selectOption("#seat","1");
    await page.tap('#keys [data-key=x]');
    assert.equal((await records()).plays,1);
  }

  // Oracle: one local player name crosses styles, the offline copy makes no account requests.
  await open("lantern-boxes");
  await page.tap(".player-card summary");
  await page.fill(".player-card input","Brook 27");
  await page.tap(".player-card button");
  await open("bridge");
  assert.equal(await page.inputValue(".player-card input"),"Brook 27");
  console.log("Checking garden");
  await checkGarden(page,base);
  console.log("Checking animation");
  await checkMotion(page,base);
  console.log("Checking board controls");
  await checkChecker(page,base);
  await checkTap(page,base);
  console.log("Checking card and dice controls");
  await checkParlor(page,base);
  await checkRetro(page,base);
  console.log("Checking player pairing");
  await checkPair(page,base);

  // Oracle: a single static document plays without fetching any module,
  // supports all selections and restores a checkpoint on demand.
  const offline = await browser.newPage({hasTouch:true,viewport:{width:360,height:820}});
  offline.setDefaultTimeout(7000);
  const documentUrl = "https://offline.test/ID-Midway.html";
  const extra = [];
  const file = await readFile(root+"/try/midway.download");
  offline.on("pageerror", err=>extra.push(err.message));
  await offline.route("**/*",async route=>{
    if (route.request().url().split("#")[0] === documentUrl) {
      await route.fulfill({contentType:"text/html",body:file});
    } else {
      extra.push(route.request().url());
      await route.abort();
    }
  });
  await offline.goto(documentUrl);
  await offline.waitForSelector('body[data-state="ready"]');
  const choices = await offline.locator("#games option").evaluateAll(nodes=>nodes.map(n=>n.value));
  assert.deepEqual(choices.slice().sort(),[...midway.keys(),...classics.keys()].sort());
  for (const choice of choices) {
    await offline.selectOption("#games",choice);
    await offline.waitForSelector('body[data-state="ready"][data-midway="'+choice+'"]');
    if(midway.has(choice)) assert.equal(JSON.parse(await offline.textContent("#records")).app_result.app_id,choice);
    const scene=offline.locator("#surface .midway-scene");
    assert.equal(await scene.count(),1,choice);
    assert.ok(await scene.isVisible(),choice+" offline surface");
    if(choice==="chess") {
      await offline.tap('.sq[data-square="52"]');
      await offline.tap('.sq[data-square="36"]');
      assert.equal(JSON.parse(await offline.textContent("#records")).plies,2);
    }
  }
  await offline.selectOption("#games","faultline");
  await offline.waitForSelector('body[data-midway="faultline"]');
  await offline.tap("#browse");
  await offline.waitForSelector("#game-dialog .shelf-card canvas");
  assert.equal(await offline.locator("#game-dialog .shelf-card canvas").count(),midway.size+classics.size);
  await offline.tap("#game-dialog .shelf-return");
  await offline.tap('[data-key="d"]');
  await offline.tap("#save");
  await offline.tap('[data-key="d"]');
  await offline.tap("#resume");
  await offline.waitForSelector("#slot:enabled");
  assert.equal(JSON.parse(await offline.textContent("#records")).turns,1);
  assert.deepEqual(extra,[]);
  console.log("Offline anthology OK",file.length,"bytes");
  await offline.close();

  if (focused) {
    assert.deepEqual(errors,[]);
    return;
  }

  // Oracle: the reference route visits the first two seams as needed,
  // builds both stairs, lights all targets, and reaches each gate at par.
  await open("basalt-borough");
  const go = key=>page.tap('[data-key="'+key+'"]');
  const walk = async (row,col)=>{
    // Tapping the occupied room is an action. A zero-length route must
    // not accidentally light the beacon before the explicit Light step.
    const {worker} = await records();
    if (worker.depth!==row || worker.slot!==col) await page.tap('[data-room="'+row+'-'+col+'"]');
  };
  await walk(2,1);
  assert.equal((await records()).moves,0);
  for (const key of ["stair-01","step","stair-12","step"]) await go(key);
  await walk(2,1);
  assert.equal((await records()).clear,true);
  await go("descend");
  await walk(0,1);
  await go("harvest");
  const mined = await records();
  assert.equal(mined.basalt_available,3);
  await page.tap("#copies summary");
  await page.tap("#copy-save");
  await page.getByText("Saved in this browser.",{exact:true}).waitFor();
  await open("basalt-borough");
  await page.tap("#copies summary");
  page.once("dialog",dialog=>dialog.accept());
  await page.tap("#copy-load");
  await page.getByText(/Opened in this tab/).waitFor();
  assert.deepEqual(await records(),mined);
  page.once("dialog",dialog=>dialog.accept());
  await go("retry");
  assert.equal((await records()).stars,2);
  await page.tap("#focus-game");
  for(let stage=2;stage<=12;stage++) {
    const r = await records();
    console.log("Walking district",r.stage,"par",r.par);
    assert.equal(r.stage,stage);
    assert.equal(r.stars,2*(stage-1));
    assert.equal(r.moves,0);
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    for(let d=0;d<3;d++) {
      if (d<Math.min(2,r.beacons)) { await walk(d,r.mines[d]); await go("harvest"); }
      if (d<r.beacons) { await walk(d,r.targets[d]); await go("light"); }
      if (d<2) {
        await go(d===0?"stair-01":"stair-12");
        await go("step");
        await go("down");
      }
    }
    await walk(2,r.exit);
    const end = await records();
    assert.ok(end.clear);
    assert.equal(end.moves,end.par);
    assert.equal(end.basalt_spent,2+r.beacons);
    if (stage<12) await go("descend");
  }
  assert.match(await page.textContent(".district-guide"),/24 of 24/);
  console.log("Verified twelve districts, 24 stars and a cold portable restore");

  {
    const tap=async (...indexes)=>{
      for(const index of indexes) await page.tap('.tabletop [data-square="'+index+'"]');
    };
    await open("connect-four");
    const result=()=>page.textContent(".board-heading [role=status]");
    const box=await page.locator(".tabletop").boundingBox();
    assert.ok(box.width>=240 && box.height>=190,JSON.stringify(box));
    await tap(0,1,0,1,0,1,0);
    assert.equal((await records()).winner,"X");
    assert.equal(await page.locator(".sq.won").count(),4);
    assert.equal(await result(),"Coral wins in 7 plays");
    await open("connect-four");
    await tap(0,1,0,1,0,1,2,1);
    assert.equal((await records()).winner,"O");
    assert.equal(await result(),"Gold wins in 8 plays");
    await open("connect-four");
    // Fill pairs of columns to alternate XXOO and OOXX across rows.
    await tap(0,2,2,2,2,2,2,0,0,0,0,0,
              1,3,3,3,3,3,3,1,1,1,1,1,
              4,6,6,6,6,6,6,4,4,4,4,4,
              5,5,5,5,5,5);
    assert.equal(await result(),"Draw after 42 plays");
    await open("connect-four");
    await page.selectOption(".board-mode","tactical");
    await tap(3);
    await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).plays===2);
    assert.equal(await page.inputValue(".board-mode"),"tactical");
    const match=await records();
    await page.tap("#save-local");
    await page.waitForSelector("#load-local:enabled");
    await open("connect-four");
    await page.tap("#load-local");
    await page.getByText("Progress restored.",{exact:true}).waitFor();
    assert.deepEqual(await records(),match);
    assert.equal(await page.inputValue(".board-mode"),"tactical");
    await page.tap("#forget-local");
    await tap(2);
    await page.selectOption(".board-mode","shared");
    await page.waitForTimeout(450);
    assert.equal((await records()).plays,3);
    console.log("Verified Connect Four win, tactical response and cancellation");
    await open("reversi");
    assert.deepEqual((await records()).choices,[19,26,37,44]);
    await tap(19);
    assert.equal((await records()).plays,1);
    assert.ok(!(await records()).choices.includes(19));
    await page.evaluate(()=>{
      for(let i=0;i<59;i++){
        const move=document.querySelector(".sq.choice:enabled");
        if(!move) break;
        move.click();
      }
    });
    assert.ok((await records()).winner);
    await open("go");
    await tap(72); // a1
    assert.equal((await records()).board[72],"X");
    for(let i=0;i<2;i++) await page.tap('#keys [data-key="pass"]');
    assert.equal((await records()).winner,"X");
    assert.equal(await result(),"Black wins 81-7 after 3 moves");
    await open("mancala");
    await tap(2);
    const state=await records();
    assert.equal(state.turn,"X");
    assert.equal(state.pits[6],1);
    assert.equal(state.pits.reduce((a,b)=>a+b),48);
    console.log("Verified Reversi through the final move, Go scoring and Mancala bonus turn");
    await open("chess");
    assert.equal(await page.locator(".tabletop .figure").count(),32);
    const first=await page.locator(".sq").nth(0).boundingBox();
    const below=await page.locator(".sq").nth(8).boundingBox();
    assert.ok(first.y+first.height<=below.y+1,"Phone squares overlap");
    await tap(52);
    assert.ok((await records()).choices.includes(36));
    await tap(36);
    assert.equal((await records()).plies,2);
    await open("chess");
    await page.getByRole("button",{name:"Two players",exact:true}).tap();
    await tap(53,45,12,28,54,38,3,39);
    assert.equal((await records()).phase,"checkmate");
    assert.equal((await records()).plies,4);
    await open("checkers");
    await tap(40,33);
    assert.equal((await records()).plies,2);
    console.log("Verified chess computer reply and shared checkmate, checkers computer reply");
  }
  {
    await open("obsidian");
    // Regression (#25677): the capability banner names the unavailable
    // shared workspaces in plain language, never the raw capability name,
    // and makes clear local notes remain available.
    const vaultStatus=await page.textContent("#status");
    assert.match(vaultStatus,/can't reach the shared notes workspace and the shared graph workspace/);
    assert.match(vaultStatus,/still works with what's saved in this browser/);
    assert.ok(!vaultStatus.includes("graph.read"),vaultStatus);
    const editor=page.locator('form[data-form-id="save_note"]');
    const name=editor.locator('[name="name"]');
    const body=editor.locator('[name="content"]');
    const save=()=>editor.locator("button").first().tap();
    const route="---\nseason: winter\n---\nPack for [[Trip]].\n✓";
    await name.fill("List");
    await body.fill(route);
    await save();
    await page.tap('[data-link="Trip"]');
    assert.equal(await name.inputValue(),"Trip");
    await body.fill("Buy train tickets");
    await save();
    await page.tap('[data-backlink="List"]');
    assert.equal(await body.inputValue(),route);
    await page.fill("#vault-search","tickets");
    assert.ok(await page.isVisible('[data-note="Trip"]'));
    assert.ok(!await page.isVisible('[data-note="List"]'));
    await page.fill("#vault-search","");
    const [file]=await Promise.all([page.waitForEvent("download"),page.tap("#vault-export")]);
    assert.match(file.suggestedFilename(),/\.md$/i);
    assert.equal(await readFile(await file.path(),"utf8"),route);
    await page.tap("#vault-new");
    assert.equal(await body.inputValue(),"");
    await page.tap('[data-note="Trip"]');
    assert.equal(await body.inputValue(),"Buy train tickets");
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    console.log("Verified linked notes, backlinks, full-text search and lossless Markdown export");
  }
  // Unknown IDs must not trigger any module fetch, including valid-looking names.
  for (const bad of ["unknown-package", "../store/launchpad"]) {
    requests.length = 0;
    await page.goto(base+"?app="+encodeURIComponent(bad));
    await page.waitForSelector('body[data-state="error"]');
    assert.deepEqual(requests,[]);
  }
  await open("tic-tac-toe");
  for (const cell of [0,3,1,4,2]) await page.locator(".ttt-cell").nth(cell).click();
  assert.equal((await records()).winner,"X");
  await open("connect-four");
  await page.click('[data-key="3"]');
  assert.equal((await records()).board[38],"X");
  await page.press("#surface","2");
  assert.equal((await records()).plays,2);

  await open("calc-basic");
  await command("0.1 + 0.2");
  assert.match(await page.textContent("#surface"),/0\.1 \+ 0\.2 = 0\.3/);
  await page.click('[data-action="m+"]');
  assert.match(await page.textContent("#surface"),/Memory: 0\.3/);

  await open("checklist");
  const add = page.locator('form[data-form-id="add_task"]');
  await add.locator('[name="id"]').fill("one");
  await add.locator('[name="text"]').fill("Return library books");
  await add.locator("button").click();
  assert.match(await page.textContent("#surface"),/Return library books/);

  await page.tap("#copies summary");
  await page.tap("#copy-save");
  await page.waitForSelector("#copy-load:enabled");
  const saved = await records();
  const [download] = await Promise.all([page.waitForEvent("download"),page.tap("#copy-download")]);
  assert.equal(download.suggestedFilename(),"checklist.id-save.json");
  const copy = await readFile(await download.path());
  await open("checklist");
  await page.tap("#copies summary");
  const load = async () => {
    page.once("dialog",dialog=>dialog.accept());
    await page.tap("#copy-load");
    await page.waitForFunction(()=>document.querySelector("#copy-status").textContent.includes("Opened in"));
  };
  await load();
  assert.deepEqual(await records(),saved);
  page.once("dialog",dialog=>dialog.accept());
  await page.tap("#copy-clear");
  await open("checklist");
  await page.tap("#copies summary");
  assert.equal(await page.isEnabled("#copy-load"),false);
  const fresh = await records();
  assert.notDeepEqual(fresh,saved);
  const upload = buffer=>page.setInputFiles("#copy-file",{name:"demo.json",mimeType:"application/json",buffer});
  await upload(Buffer.from(copy.toString().replace("library","garden")));
  await page.waitForFunction(()=>document.querySelector("#copy-status").textContent.includes("damaged"));
  assert.deepEqual(await records(),fresh);
  page.once("dialog",dialog=>dialog.dismiss());
  await upload(copy);
  await page.waitForFunction(()=>document.querySelector("#copy-status").textContent.includes("cancelled"));
  assert.deepEqual(await records(),fresh);
  page.once("dialog",dialog=>dialog.accept());
  await upload(copy);
  await page.waitForFunction(()=>document.querySelector("#copy-status").textContent.includes("Opened in"));
  assert.deepEqual(await records(),saved);
  assert.equal(requests.length,1);
  console.log("Verified checklist recovery across tab reloads, corruption and file transfer");
  await open("checklist");
  await add.locator('[name="id"]').fill("one");
  await add.locator('[name="text"]').fill("Call library");
  await add.locator("button").tap();
  await add.locator('[name="text"]').fill("Buy apples");
  await add.locator("button").tap();
  {
    const task = page.locator('[data-task="one"]');
    const op = name=>task.locator('[data-op="'+name+'"]').tap();
    await op("toggle");
    assert.equal(await task.locator('[role="checkbox"]').getAttribute("aria-checked"),"true");
    assert.equal(await page.getAttribute("#task-progress","aria-valuenow"),"50");
    await page.tap('[data-filter="open"]');
    assert.equal(await task.isVisible(),false);
    await page.tap('[data-filter="all"]');
    await page.fill("#task-search","apple");
    assert.equal(await task.isVisible(),false);
    await page.fill("#task-search","");
    await op("edit");
    await task.locator('[name="text"]').fill("Renew book");
    await op("save");
    assert.match(await task.textContent(),/Renew book/);
    await op("edit");
    await op("down");
    assert.equal((await records()).tasks.at(-1).id,"one");
    if (!await task.locator('[data-op="delete"]').isVisible()) await op("edit");
    page.once("dialog",dialog=>dialog.accept());
    await op("delete");
    assert.equal(await task.count(),0);
    assert.equal(await page.getAttribute("#task-progress","aria-valuenow"),"0");
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth));
    console.log("Verified checklist progress, filtering, instant search, editing, reordering and deletion");
  }


  // Check the actual guest records, not just the view or sent JSON.
  for (const [id,form,values,check] of [
    ["irc","send_chat",{text:"Local hello"},r=>r.messages.at(-1)?.text==="Local hello"],
    ["phpbb","create_topic",{title:"Weekend",body:"Let's meet"},r=>r.topics.at(-1)?.body==="Let's meet" && r.topics.at(-1).title==="Weekend"],
    ["instagram","add_caption",{caption:"Garden"},r=>r.media.at(-1)?.caption==="Garden"],
    ["twitter","compose_post",{body:"Good day"},r=>r.posts.at(-1)?.body==="Good day"],
    ["obsidian","save_note",{name:"Plan",content:"Shopping"},r=>r.active_note==="Plan"],
    ["sheets","set_cell",{cell:"A2",expr:"40"},r=>r.last_reply==="SET_OK A2=40"],
  ]) {
    await open(id);
    const entry = page.locator('form[data-form-id="'+form+'"]');
    if (id === "sheets") {
      const expr = entry.locator('[name="expr"]');
      const address = entry.locator('[name="cell"]');
      const select = id => page.locator("#surface").getByRole("button", {name:id, exact:true}).press("Enter");
      assert.equal(await expr.inputValue(), "10");
      await expr.selectText();
      await expr.pressSequentially("11");
      assert.match(await entry.innerText(), /Unsaved draft/);
      await select("B1");
      assert.equal(await expr.inputValue(), "=sum(A1:A3)");
      assert.equal((await records()).values.A1, 10);
      await select("A1");
      assert.equal(await expr.inputValue(), "11");
      await entry.getByRole("button", {name:"Set Cell"}).press("Enter");
      assert.equal(await expr.inputValue(), "11");
      assert.doesNotMatch(await entry.innerText(), /Unsaved draft/);
      assert.equal((await records()).values.B1, 61);
      assert.equal((await records()).values.B2, 91.5);
      await address.fill("B2");
      assert.equal(await expr.inputValue(), "=round(B1 * 1.5, 2)");
      assert.match(await entry.innerText(), /Value: 91\.5/);
      await page.reload();
      await expr.waitFor();
      assert.equal(await expr.inputValue(), "11");
      await select("B1");
      assert.equal(await expr.inputValue(), "=sum(A1:A3)");
      assert.equal((await records()).values.B1, 61);
    }
    for (const [key,value] of Object.entries(values)) await entry.locator('[name="'+key+'"]').fill(value);
    await entry.locator("button").first().tap();
    assert.ok(check(await records()),id+" form · "+await page.textContent("#records"));
    if (portable.has(id)) {
      await page.tap("#copies summary");
      await page.tap("#copy-save");
      await page.waitForSelector("#copy-load:enabled");
      await open(id);
      await page.tap("#copies summary");
      await load();
      assert.ok(check(await records()),id+" restored form · "+await page.textContent("#records"));
    }
    if (id === "irc") {
      await page.tap(".local-channels button:nth-child(2)");
      assert.equal((await records()).active_channel,"#general");
      await page.tap(".local-channels button:first-child");
      assert.match(await page.textContent("#surface"),/Local hello/);
    }
    if (id === "phpbb") {
      assert.match(await page.textContent("#surface"),/Let's meet/);
      await page.getByText("Reply locally").tap();
      assert.equal(await page.inputValue("#command"),"reply t1 ");
      await command("reply t1 Count me in");
      assert.equal((await records()).posts.at(-1).body,"Count me in");
    }
    if (id === "instagram") {
      assert.match(await page.textContent("#surface"), /Garden/);
      assert.equal(await page.locator("#surface img").count(),0,"a caption has no associated photo");
    }
    console.log("Verified form",id);
  }
  for (const [id,keys,check] of [
    // Oracle: both stair builds consume the initial two blocks and enable
    // reaching the isolated chamber, crossing an unbuilt stair is refused.
    ["basalt-borough",["down"],r=>r.outcome==="isolated-room" && r.worker.depth===0],
    ["basalt-borough",["stair-01","step","down","stair-12","step","down","right"],
      r=>r.worker.depth===2 && r.worker.slot===1 && r.basalt_available===0 && r.clock===2],
    ["cells",["step"],r=>r.generation===1],
    ["slipstream-sleds",["a","k","a","k","a","k","a","l"],r=>r.round===4 && r.distance_p1===4 && r.distance_p2===5],
    // A loose stitch expires on tick five. Restarting must clear the fallen state.
    ["cloud-cobbler",["stitch","wait","wait","wait","east"],r=>r.tick===5 && r.phase==="fallen"],
    ["cloud-cobbler",["east","reset","stitch","east","east","east"],r=>r.tick===4 && r.player_x===5 && r.phase==="complete"],
    ["burrow",["dig-e","dig-e","dig-s","walk-e"],r=>r.cleared_count===3],
    ["colony",["mine-e","walk-w","deposit"],r=>r.stored_ore===1],
    ["orbit",["right-fire"],r=>r.tick===1 && r.score===10],
    ["chip8",["frame"],r=>r.cycles===9 && r.v[0]===5],
  ]) {
    await open(id);
    for (const key of keys) await page.tap('[data-key="'+key+'"]');
    assert.ok(check(await records()),id+" touch · "+await page.textContent("#records"));
    if (id === "slipstream-sleds") {
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth),id+" 360px viewport overflow");
      assert.ok(await page.locator("#keys button").evaluateAll(nodes=>nodes.length===6 && nodes.every(n=>n.offsetHeight>=44)),id+" touch target size");
    }
    console.log("Verified touch",id);
  }
  await open("cloud-cobbler");
  {
    const fly=async (...actions)=>{
      for(const action of actions) await page.tap('#keys [data-key="'+action+'"]');
    };
    assert.ok(await page.locator("#surface svg").count());
    await fly("stitch","east","east","east","next");
    assert.equal((await records()).stage,2);
    const original=(await records()).lane;
    await fly("shift");
    assert.notEqual((await records()).lane,original);
    await fly("undo");
    assert.equal((await records()).lane,original);
    await fly("shift",...Array(6).fill("east"));
    assert.equal((await records()).stars,6);
    assert.equal((await records()).phase,"complete");
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    console.log("Verified illustrated skies, switching lanes, undo and six stars");
  }
  // Wait alone at the boundary, then move by keyboard for the falling case.
  await open("cloud-cobbler");
  for (const key of ["stitch","wait","wait","wait","wait"])
    await page.tap('#keys [data-key="'+key+'"]');
  assert.equal((await records()).outcome,"stitch-expired");
  await page.press("#surface","ArrowRight");
  assert.equal((await records()).phase,"fallen");
  await open("jira");
  await page.tap('[data-action="create_issue"]');
  await command("create Plan trip");
  assert.equal((await records()).issues.at(-1).title,"Plan trip");
  await open("notes-wall");
  await command("add Lunch");
  assert.equal((await records()).count,1);
  await open("timers");
  await command("start tea 1s");
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).rang===1);
  await page.setViewportSize({width:1200,height:900});
  await open("chess");
  await page.selectOption("#seat","2");
  assert.match(await page.textContent("#records"),/"p2"/);
  await open("bricks");
  assert.equal(await page.textContent("#pause"),"Start");
  const before = Number((await page.textContent("#surface")).match(/T=(\d+)/)[1]);
  await page.click("#step");
  const after = Number((await page.textContent("#surface")).match(/T=(\d+)/)[1]);
  assert.equal(after,before+1);
  assert.deepEqual(errors,[]);
  console.log("Verified",expected.length,"Roc launches plus touch, keyboard, seat, clock and form input");
}
try {
  await exercise();
} finally {
  await browser.close();
}
