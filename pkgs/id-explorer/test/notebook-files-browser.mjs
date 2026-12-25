import assert from "node:assert/strict";

const control=(page,name)=>page.getByRole("button",{name,exact:true});
const state=(page,text)=>page.locator(".nb-storage").filter({hasText:text}).waitFor();
const name=page=>page.getByLabel("Notebook name");
const base=page=>page.getByLabel("Code · c_base");
const expand=page=>page.locator(".nb-library > details > summary").click();
const fits=page=>page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth);

export async function checkFiles(browser,open,errors) {
  const context=await browser.newContext({viewport:{width:320,height:620}});
  try {
    const a=await open(context,"notebook",errors);
    const b=await open(context,"notebook",errors);
    await name(a).fill("Cost / kg");
    await base(a).fill("base = 23");
    const guarded=page=>page.evaluate(()=>!window.dispatchEvent(new Event("beforeunload",{cancelable:true})));
    assert.ok(await guarded(a));
    await base(a).press("Control+s");
    await state(a,"Saved on this device");
    assert.equal(await guarded(a),false);
    await expand(b);
    await control(b,"Cost / kg").click();
    await state(b,"Opened on this device");
    assert.equal(await base(b).inputValue(),"base = 23");
    assert.equal(await b.locator(".nb-cell output").count(),0);
    assert.match(await b.textContent("#records"),/Draft/);
    await base(a).fill("base = 42");
    await state(a,"Saved on this device");
    await base(b).fill("base = 31");
    await state(b,"Changed or removed");
    assert.ok(await guarded(b));
    await name(b).fill("Other working copy");
    await control(b,"Save a copy").click();
    await state(b,"Saved on this device");
    await b.close();
    await a.close();

    const c=await open(context,"notebook",errors);
    await expand(c);
    await control(c,"Other working copy").waitFor();
    await c.getByLabel("Find a notebook").fill("COST");
    assert.equal(await c.locator(".nb-open").count(),1);
    await c.locator(".nb-results summary").click();
    const historical=c.getByRole("button",{name:/^Open copy/}).first();
    await historical.waitFor();
    assert.ok(await fits(c));
    if (process.env.STORE_SCREENSHOTS)
      await c.screenshot({path:process.env.STORE_SCREENSHOTS+"/"+browser.browserType().name()+"-versions.png",fullPage:true});
    // Reopening an automatic draft should never let history silently replace it.
    await c.getByText(/Recovered draft/).waitFor();
    c.once("dialog",dialog=>dialog.accept());
    await historical.click();
    await state(c,"Earlier version");
    assert.equal(await base(c).inputValue(),"base = 23");
    assert.equal(await name(c).inputValue(),"Cost / kg copy");
    await control(c,"Save notebook").click();
    await state(c,"Saved on this device");
    await expand(c);
    await control(c,"Cost / kg").click();
    await state(c,"Opened on this device");
    assert.equal(await base(c).inputValue(),"base = 42");
    await c.setViewportSize({width:1220,height:840});
    await expand(c);
    const row=c.locator(".nb-results article").filter({has:control(c,"Cost / kg copy")});
    c.once("dialog",dialog=>dialog.accept());
    await row.getByRole("button",{name:"Remove",exact:true}).click();
    await state(c,"Removed from this device");
    await c.locator(".nb-library > details > summary").filter({hasText:"Notebooks · 2"}).waitFor();
    assert.equal(await base(c).inputValue(),"base = 42");
    c.once("dialog",dialog=>dialog.accept());
    await Promise.all([c.waitForEvent("load"),base(c).evaluate(editor=>{
      editor.value="discard me";
      editor.dispatchEvent(new Event("input"));
      document.getElementById("restart").click();
    })]);
    await expand(c);
    await control(c,"Cost / kg").click();
    await state(c,"Opened on this device");
    assert.equal(await base(c).inputValue(),"base = 42");
    await c.close();

    const device=await open(context,"notebook",errors,true);
    await device.evaluate(()=>{
      const {port1,port2}=new MessageChannel();
      window.operations=[];
      window.replies=[{status:"cancelled"},{status:"ok",text:"[]"},
        {status:"ok",text:JSON.stringify({nbformat:4,cells:[
          {id:"safe",source:"1 / 0",cell_type:"code",outputs:[{html:"<script>throw Error()</script>"}]},
        ]})},{status:"ok"}];
      port1.onmessage=event=>{
        const msg=JSON.parse(event.data);
        window.operations.push(msg);
        port1.postMessage(JSON.stringify({id:msg.id,...window.replies.shift()}));
      };
      window.postMessage("id.notebook.files/v1",location.origin,[port2]);
    });
    await device.waitForSelector("body[data-notebook-files=ready]");
    const initial=await base(device).inputValue();
    for (const text of [/Open cancelled/,/Could not open/,/Review these cells/]) {
      await control(device,"Open .ipynb").click();
      await device.getByText(text).waitFor();
      if (!text.test("Review these cells")) assert.equal(await base(device).inputValue(),initial);
    }
    await name(device).fill("Analysis/01");
    await control(device,"Export source").click();
    await device.getByText("File saved on this device.").waitFor();
    const calls=await device.evaluate(()=>window.operations);
    assert.deepEqual(calls.map(m=>m.action),["open","open","open","save"]);
    assert.equal(calls[3].name,"Analysis-01");
    assert.equal(calls[3].format,"ipynb");
    const [cell]=JSON.parse(calls[3].text).cells;
    assert.equal(cell.source,"1 / 0");
    assert.deepEqual(cell.outputs,[]);
    assert.equal(await device.locator(".nb-cell output").count(),0);
    await device.close();

    await context.addInitScript(()=>Object.defineProperty(window,"indexedDB",{get(){throw Error("Disabled");}}));
    const d=await open(context,"notebook",errors);
    await state(d,"storage unavailable");
    await name(d).fill("Offline");
    await control(d,"Save notebook").click();
    await state(d,"storage unavailable");
    const [download]=await Promise.all([d.waitForEvent("download"),control(d,"Export source").click()]);
    assert.equal(download.suggestedFilename(),"Offline.ipynb");
  } finally { await context.close(); }
}
