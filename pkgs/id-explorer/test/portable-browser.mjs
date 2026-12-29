// Usage from pkgs/id-explorer after building the portable apps with
// roc-web-wasm/build-apps.sh: node --experimental-transform-types test/portable-browser.mjs
// Oracle: a file moved to an empty second context must reproduce the
// original guest records and the same next action as uninterrupted use.
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {chromium} from "playwright-core";
import {encodeSave, maxBytes, portable} from "../player/saves.mjs";
import {starterResponse} from "../src/starter.ts";

if (process.argv.length !== 2) throw new Error("usage: node test/portable-browser.mjs");

const command = text=>async page=>{
  await page.fill("#command",text);
  await page.press("#command","Enter");
};
const tap = (...keys)=>async page=>{
  for (const key of keys) await page.tap('[data-key="'+key+'"]');
};
const form = (id,fields)=>async page=>{
  const entry = page.locator('form[data-form-id="'+id+'"]');
  for (const [field,value] of Object.entries(fields)) await entry.locator('[name="'+field+'"]').fill(value);
  await entry.locator("button").first().tap();
};
// The table is independent of the allowlist. Losing a guest or adding an
// unexercised guest must fail even when every remaining row passes.
const cases = [
  ["checklist",command("add one Return books"),r=>r.items===1 && r.done===0,
    command("check one"),r=>r.items===1 && r.done===1],
  ["obsidian",form("save_note",{name:"Route",content:"Take the train"}),r=>r.active_note==="Route",
    form("save_note",{name:"Stops",content:"See [[Route]]"}),r=>r.active_note==="Stops" && r.notes.some(n=>n.name==="Route")],
  ["sheets",command("set A2 40"),r=>r.values.A2===40 && r.values.B1===80,
    command("set A1 12"),r=>r.values.B1===82 && r.values.B2===123],
  ["jira",command("create Plan trip"),r=>r.issues.at(-1)?.title==="Plan trip",
    command("create Buy tickets"),r=>r.issues.at(-1)?.title==="Buy tickets" && r.issues.at(-2)?.title==="Plan trip"],
  ["mind-map",command("add trip R Plan a trip"),r=>r.nodes.some(n=>n.id==="trip" && n.name==="Plan a trip"),
    command("link trip Q"),r=>r.outcome==="linked" && r.cross_links.length===1],
  ["sticky-didit",command("note home Water the plants"),r=>r.notes.at(-1)?.body==="Water the plants",
    command("note office Return key"),r=>r.notes.at(-1)?.body==="Return key" && r.notes.at(-2)?.note_id==="home"],
  ["phpbb",form("create_topic",{title:"Weekend",body:"Trip plans"}),r=>r.topics.at(-1)?.body==="Trip plans",
    command("reply t1 Count me in"),r=>r.posts.at(-1)?.body==="Count me in"],
  ["irc",form("send_chat",{text:"First stop"}),r=>r.messages.at(-1)?.text==="First stop",
    form("send_chat",{text:"Last stop"}),r=>r.messages.at(-1)?.text==="Last stop" && r.messages.at(-2)?.text==="First stop"],
  ["calc-basic",command("0.1 + 0.2"),r=>r.ans==="0.3",command("ans * 10"),r=>r.ans==="3"],
  ["sketch",command("rect box 20 30"),r=>r.visible_strokes.some(s=>s.id==="box" && s.shape==="rect"),
    command("undo box"),r=>!r.visible_strokes.length && r.tombstones.includes("box")],
  ["cloud-cobbler",tap("stitch","east"),r=>r.tick===2 && r.player_x===3,
    tap("east","east"),r=>r.tick===4 && r.phase==="complete"],
  ["basalt-borough",tap("stair-01","step","down"),r=>r.worker.depth===1 && r.basalt_available===1,
    tap("stair-12","step","down"),r=>r.worker.depth===2 && r.basalt_available===0],
];
const ids = cases.map(([id])=>id).sort();
assert.deepEqual(ids,[...portable].sort());
const catalog = await readFile("src/packaged.json");
const selected = JSON.parse(catalog).filter(row=>!row.service && portable.has(row.id));
assert.deepEqual(selected.map(row=>row.id).sort(),ids);

const base = "https://id.test/try/player/";
const web = "../id/examples/roc-web-wasm/web/";
const assets = {
  async fetch(req) {
    for(const asset of ["community/target.mjs","community/portraits.mjs"]) if(req.url===new URL("../"+asset,base).href) {
      return new Response(await readFile(asset),{headers:{"Content-Type":"text/javascript"}});
    }
    assert.ok(req.url.startsWith(base),req.url);
    const path = req.url.slice(base.length) || "index.html";
    const shared = ["runtime.mjs","live-session.mjs", "run-replay.mjs","midway.mjs","renderer.mjs","styles.css"];
    const root = shared.includes(path) || path.startsWith("apps/") ? web : "player/";
    const type = path.endsWith(".css") ? "text/css" : path.endsWith(".html") ? "text/html" : "application/json";
    const body = path==="catalog.json" ? JSON.stringify(selected) : await readFile(root+path);
    return new Response(body,{headers:{"Content-Type":type}});
  },
};
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
const records = async page=>JSON.parse(await page.textContent("#records"));
const view = page=>page.innerText("#surface");
const status = (page,text)=>page.locator("#copy-status").filter({hasText:text}).waitFor();
async function open(context,id,errors) {
  const page = await context.newPage();
  page.setDefaultTimeout(6000);
  const modules = [];
  page.on("pageerror",err=>errors.push(err.message));
  await page.route("**/*",async route=>{
    const url = route.request().url();
    try {
      if (url.endsWith(".wasm")) modules.push(url);
      const res = await starterResponse(new Request(url),assets);
      await route.fulfill({status:res.status,headers:Object.fromEntries(res.headers),body:Buffer.from(await res.arrayBuffer())});
    } catch (err) {
      errors.push(url+" "+err.message);
      await route.abort();
    }
  });
  await page.goto(base+"?app="+id);
  await page.waitForSelector("body[data-state]");
  assert.equal(await page.getAttribute("body","data-state"),"ready",
    id+" · "+await page.textContent("#status")+" · "+errors.join(", "));
  assert.deepEqual(modules,[base+"apps/"+id+"-web.wasm"]);
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  assert.ok(await page.isVisible("#copies"));
  // From here onward even a successful background request is a failure.
  const rejectNetwork = request=>errors.push("unexpected request "+request.url());
  page.on("request",rejectNetwork);
  await context.setOffline(true);
  return {page,rejectNetwork};
}
async function exercise([id,first,firstOK,next,nextOK]) {
  const errors = [];
  const options = {hasTouch:true,viewport:{width:360,height:820},serviceWorkers:"block"};
  const a = await browser.newContext(options);
  const b = await browser.newContext(options);
  try {
    const {page:source} = await open(a,id,errors);
    const initial = await view(source);
    await first(source);
    const before = await records(source);
    assert.ok(firstOK(before),id+" first action "+JSON.stringify(before));
    const visible = await view(source);
    assert.notEqual(visible,initial,id+" has no visible change");
    await source.tap("#copies summary");
    await source.tap("#copy-save");
    await status(source,"Saved in this browser");
    const [download] = await Promise.all([source.waitForEvent("download"),source.tap("#copy-download")]);
    assert.equal(download.suggestedFilename(),id+".id-save.json");
    const bytes = await readFile(await download.path());
    const file = JSON.parse(bytes);
    assert.equal(file.app,id);
    assert.equal(file.version,selected.find(row=>row.id===id).version);
    await next(source);
    const after = await records(source);
    assert.ok(nextOK(after),id+" next action "+JSON.stringify(after));
    source.once("dialog",dialog=>dialog.accept());
    await source.tap("#copy-load");
    await status(source,"Opened in this tab");
    assert.deepEqual(await records(source),before);

    const {page:target,rejectNetwork} = await open(b,id,errors);
    await target.tap("#copies summary");
    assert.ok(await target.isDisabled("#copy-load"));
    const fresh = await records(target);
    assert.notDeepEqual(fresh,before);
    const upload = buffer=>target.setInputFiles("#copy-file",{name:"move.json",mimeType:"application/json",buffer});
    target.once("dialog",dialog=>dialog.accept());
    await upload(bytes);
    await status(target,"Opened in this tab");
    assert.deepEqual(await records(target),before);
    // Calc's restore deliberately sets last_msg to RESTORED. Its display,
    // tape, memory and all other visible text must still match exactly.
    if (id==="calc-basic") {
      assert.match(visible,/Status: RESULT 0\.3$/m);
      assert.equal(await view(target),visible.replace("Status: RESULT 0.3","Status: RESTORED"));
    } else assert.equal(await view(target),visible);
    assert.ok(await target.isDisabled("#copy-load"));
    await next(target);
    assert.deepEqual(await records(target),after);
    // Try a different app and a different version with valid checksums.
    const other = id==="checklist" ? "sheets" : "checklist";
    for (const [bad,message] of [
      [Buffer.from(await encodeSave({id:other,version:file.version},file.snapshot)),"belongs to "+other],
      [Buffer.from(await encodeSave({id,version:file.version+".next"},file.snapshot)),"different version"],
      [Buffer.alloc(maxBytes+1),"up to 512 KB"],
    ]) {
      await upload(bad);
      await status(target,message);
      assert.deepEqual(await records(target),after);
    }
    // Whitespace is valid after JSON. Prove the inclusive byte limit with
    // the real content, as well as the one-byte overflow above.
    target.once("dialog",dialog=>dialog.accept());
    await upload(Buffer.concat([bytes,Buffer.alloc(maxBytes-bytes.length,32)]));
    await status(target,"Opened in this tab");
    assert.deepEqual(await records(target),before);

    // A cold launch reopens the last import without any manual checkpoint.
    // An explicit confirmed reset alone returns to the original state.
    target.off("request",rejectNetwork);
    await b.setOffline(false);
    await target.reload();
    await target.waitForSelector('body[data-state="ready"] #activity[data-recovered]');
    assert.deepEqual(await records(target),before,id+" automatic recovery");
    target.once("dialog",dialog=>dialog.accept());
    await Promise.all([target.waitForEvent("load"),target.tap("#restart")]);
    await target.waitForSelector('body[data-state="ready"]');
    assert.deepEqual(await records(target),fresh);
    assert.deepEqual(errors,[]);
    console.log("Verified offline copy, fresh import, continuation and refusals",id,bytes.length);
  } finally {
    await Promise.all([a.close(),b.close()]);
  }
}

const failures = [];
try {
  for (const row of cases) {
    try { await exercise(row); }
    catch (err) { console.error(row[0],err); failures.push(row[0]); }
  }
  console.log("Verified",cases.length-failures.length,"of",cases.length,"portable guests");
  assert.deepEqual(failures,[]);
} finally { await browser.close(); }
