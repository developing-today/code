// Real hosted UI, two independent WebView-sized sessions and a signed-out reader.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { origin } from "./launchpad-fixture.mjs";
import { mf } from "./save-browser-worker.mjs";
if (process.argv.length !== 2) throw Error("Usage: node test/pages-browser.mjs");
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const pages = origin + "/try/pages/";
let browser, owner, writer;
const errors = [];
async function mobile(signIn = true) {
  const p = await browser.newPage({ignoreHTTPSErrors:true,serviceWorkers:"block",isMobile:true,hasTouch:true,
    userAgent:"Mozilla/5.0 Android IDLaunchpadAndroid/1.0",viewport:{width:360,height:760}});
  p.on("pageerror",error=>errors.push(error.message));
  p.on("console",m=>{if (m.type()==="error") console.log(m.text().slice(0,230));});
  p.setDefaultTimeout(14000);
  if (signIn) {
    await p.goto(origin+"/try/store/?account=1");
    await p.locator("#active-profile .id-person").waitFor();
    const profile = p.locator("dialog.id-inspector[open]");
    await profile.waitFor();
    await profile.getByRole("button",{name:"Done",exact:true}).tap();
    await profile.waitFor({state:"detached"});
  }
  return p;
}
async function shot(p, name) {
  if (process.env.FLEET_OUTPUT_DIR) await p.screenshot({path:process.env.FLEET_OUTPUT_DIR+"/"+name+".png"});
}
const edit = p=>p.locator(".ProseMirror[contenteditable=true]");
const saved = p=>p.locator("#save-status").filter({hasText:"Saved"}).waitFor();
const hasText = (p,text)=>p.waitForFunction(s=>document.querySelector(".ProseMirror")?.textContent.includes(s),text);
try {
  const {port} = await mf.ready;
  browser = await chromium.launch({executablePath:process.env.CHROME_BIN,args:["--no-proxy-server","--ignore-certificate-errors",
    "--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"]});
  owner = await mobile();
  writer = await mobile();
  await owner.setViewportSize({width:390,height:844});
  const collaborator = await writer.evaluate(async()=> (await (await fetch("/try/player/profile")).json()).id);
  await owner.locator(".id-shell-toggle").tap();
  await owner.locator('.id-shell-nav a[href="/try/pages/"]').tap();
  await owner.locator("#new-page:enabled").tap();
  assert.equal(await owner.locator("#page-scope").inputValue(),"personal");
  await owner.locator("#page-title").fill("Flight journal");
  await owner.locator("#individual-access summary").tap();
  await owner.locator("#page-writers").fill(collaborator);
  await owner.locator("#save-page").tap();
  await edit(owner).waitFor();
  const url = owner.url();
  assert.ok(url.startsWith(pages+"?id="));
  await owner.evaluate(() => window.scrollTo(0, 0));
  const geometry = await owner.evaluate(() => {
    const editor = document.querySelector(".ProseMirror[contenteditable=true]")?.getBoundingClientRect();
    const toolbar = document.querySelector(".page-tools")?.getBoundingClientRect();
    return {
      width: innerWidth,
      height: innerHeight,
      scrollY,
      editorTop: editor?.top,
      toolbarBottom: toolbar?.bottom,
    };
  });
  assert.equal(geometry.width, 390, "the page-editor oracle uses the requested mobile viewport");
  assert.equal(geometry.scrollY, 0, "visibility is measured before scrolling the page");
  assert.ok(geometry.editorTop >= geometry.toolbarBottom && geometry.editorTop < geometry.height,
    "the editable area begins below the collapsed toolbar within the 390px viewport");
  for (const label of ["Bold", "Italic", "Insert image"]) {
    assert.ok(await owner.getByRole("button", {name:label}).isVisible(), `${label} remains in the first toolbar row`);
  }
  const more = owner.getByRole("button", {name:"More formatting"});
  // A new document has no selected link. Its contextual removal command
  // should stay hidden even when the formatting group is expanded.
  const extraButtons = owner.locator('.page-extra button:not([aria-label="Remove link"])');
  assert.equal(await more.getAttribute("aria-expanded"), "false");
  assert.ok(await extraButtons.count() > 0, "the collapsed formatting group contains commands");
  await more.tap();
  assert.equal(await more.getAttribute("aria-expanded"), "true");
  assert.equal(await owner.locator('.page-extra button[aria-label="Remove link"]').isHidden(), true);
  const extraGeometry = await extraButtons.evaluateAll(buttons => buttons.map(button => {
    const rect = button.getBoundingClientRect();
    return {label:button.getAttribute("aria-label"),width:rect.width,height:rect.height,top:rect.top,bottom:rect.bottom};
  }));
  assert.ok(extraGeometry.every(button => button.label && button.width > 0 && button.height > 0 &&
    button.top >= 0 && button.bottom <= geometry.height),
  "one More tap exposes every applicable formatting command within the 390px viewport");
  await more.tap();
  assert.equal(await more.getAttribute("aria-expanded"), "false");
  await edit(owner).tap();
  await owner.keyboard.type("## ");
  await owner.keyboard.type("Spring migration");
  await edit(owner).locator("h2").waitFor();
  await owner.keyboard.press("Enter");
  await owner.keyboard.type("Found a flock at dusk.");
  await saved(owner);
  await writer.goto(url);
  await hasText(writer,"at dusk.");
  await edit(writer).tap();
  await writer.keyboard.press("Control+End");
  await writer.keyboard.type(" Herons.");
  await hasText(owner,"Herons.");
  await owner.locator(".page-peer-caret").first().waitFor({state:"attached"});
  await owner.locator("#neighbors .id-person").first().waitFor({state:"attached"});
  await shot(owner,"pages-cursor");
  // Two unconfirmed insertions start against a common document version.
  await Promise.all([owner,writer].map(async (p,index)=>{
    await edit(p).focus();
    await p.keyboard.press("Control+End");
    await p.keyboard.insertText(index ? " North." : " South.");
  }));
  for (const p of [owner,writer]) {
    await hasText(p,"North.");
    await hasText(p,"South.");
    await saved(p);
  }
  const png = await owner.evaluate(()=>{
    const c=document.createElement("canvas"); c.width=110;c.height=56;
    const g=c.getContext("2d");g.fillStyle="#047c80";g.fillRect(0,0,c.width,c.height);
    g.fillStyle="#acead9";g.fillText("Field sketch",22,30);
    return c.toDataURL().split(",")[1];
  });
  await more.tap();
  await owner.getByRole("button",{name:"Bullet list",exact:true}).waitFor();
  await more.tap();
  const picker=owner.waitForEvent("filechooser");
  await owner.getByRole("button",{name:"Insert image"}).tap();
  await (await picker).setFiles({
    name:"field.png",mimeType:"image/png",buffer:Buffer.from(png,"base64"),
  });
  await writer.waitForFunction(()=>document.querySelector(".ProseMirror img[src^='data:image/']")?.naturalWidth===110);
  await saved(owner);
  assert.ok(await writer.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
  await shot(writer,"pages-shared");
  const guest=await mobile(false);
  await guest.goto(url);
  await guest.locator("#notice").filter({hasText:/unavailable/}).waitFor();
  assert.ok(!(await guest.locator("body").innerText()).includes("Spring migration"));
  await writer.locator("#fork-page").tap();
  await writer.waitForURL(next=>next.href!==url);
  const copy=writer.url();
  await hasText(writer,"South.");
  await writer.goto(url);
  await edit(writer).waitFor();
  await owner.locator("#edit-access").tap();
  await owner.locator("#individual-access summary").tap();
  await owner.locator("#page-writers").fill("");
  await owner.locator("#save-page").tap();
  await writer.locator("#notice").filter({hasText:/access changed/}).waitFor();
  assert.equal(await writer.locator(".ProseMirror").count(),0);
  await writer.goto(copy);
  await hasText(writer,"Herons.");
  await writer.reload();
  await hasText(writer,"North.");
  assert.equal(await writer.locator("#source-page").isVisible(),false);
  await writer.goto(pages);
  await writer.locator("#search-pages").fill("Flight");
  await writer.locator("[data-page-id]").first().waitFor();
  assert.equal(await writer.locator("[data-page-id]").count(),1);
  // Hold the writer's request until the owner has widened the audience.
  // Back/Close must report pending work. Nobody else may see this text yet.
  await owner.locator("#edit-access").tap();
  await owner.locator("#individual-access summary").tap();
  await owner.locator("#page-writers").fill(collaborator);
  await owner.locator("#save-page").tap();
  await owner.locator("#page-options").waitFor({state:"hidden"});
  await writer.goto(url);
  await edit(writer).waitFor();
  let unblock, sent;
  const held=new Promise(done=>unblock=done), waiting=new Promise(done=>sent=done);
  await writer.route("**/try/pages/api",async route=>{
    if (route.request().postDataJSON().steps?.length) { sent(); await held; }
    await route.continue();
  });
  await edit(writer).focus();
  await writer.keyboard.press("Control+End");
  await writer.keyboard.insertText(" Private note.");
  await Promise.race([waiting,new Promise((_,fail)=>setTimeout(()=>fail(Error("Writer did not send edits")),10000).unref())]);
  assert.equal(await writer.evaluate(()=>window.launchpadHasPendingEdits()),true);
  await owner.locator("#edit-access").tap();
  await owner.locator("#page-scope").selectOption("public");
  await owner.locator("#save-page").tap();
  await owner.locator("#page-options").waitFor({state:"hidden"});
  unblock();
  const confirm=writer.getByRole("button",{name:"Save to public page",exact:true});
  await confirm.waitFor();
  assert.equal(await writer.evaluate(()=>window.launchpadFlushEdits()),false);
  await guest.reload();
  await hasText(guest,"Spring migration");
  assert.equal((await guest.locator(".ProseMirror").innerText()).includes("Private note."),false);
  await confirm.tap();
  await hasText(guest,"Private note.");
  await saved(writer);
  assert.equal(await writer.evaluate(()=>window.launchpadFlushEdits()),true);
  assert.deepEqual(errors,[]);
  console.log("Verified Pages creation, Markdown heading, presence, concurrent convergence, image sync, fork, revocation, reload and search.");
} catch (error) {
  console.log("Page errors",errors);
  for(const p of [owner,writer]) if (p) {
    console.log(p.url(),(await p.locator("body").innerText()).slice(0,560));
    await shot(p,p===owner?"pages-error-a":"pages-error-b");
  }
  throw error;
} finally {
  await browser?.close();
  await mf.dispose();
}
