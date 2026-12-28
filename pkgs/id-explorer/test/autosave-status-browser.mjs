// Runs against the real host autosave controller, DOM and IndexedDB in Chromium.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage();
  // Serve the real modules from their deployed paths so relative player
  // and community imports resolve without opening any network access.
  const modules=new Map([
    ["/try/player/progress.mjs","player/progress.mjs"],
    ["/try/player/saves.mjs","player/saves.mjs"],
    ["/try/player/club/identity.mjs","player/club/identity.mjs"],
    ["/try/community/portraits.mjs","community/portraits.mjs"],
  ]);
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if (url.origin!=="https://id.test" || route.request().method()!=="GET") return route.abort();
    const module=modules.get(url.pathname);
    if (module) return route.fulfill({body:await readFile(module),contentType:"text/javascript"});
    if (url.pathname!=="/") return route.abort();
    const ids=["note","cloud","resume","previous","forget","private","keep","refresh","clear","history","description"];
    return route.fulfill({contentType:"text/html",body:
      '<main id="autosave">'+ids.map(id=>'<button id="auto-'+id+'"></button>').join("")+'</main>'});
  });
  await page.goto("https://id.test/");
  const note=page.locator("#auto-note");
  await page.evaluate(async()=>{
    const {installProgress}=await import("/try/player/progress.mjs");
    window.frame=0;
    window.progressTest=installProgress({id:"pacifism",version:"fixture"},{
      hosted:false,capture:()=>({state:JSON.stringify({frame:window.frame})}),
    });
    window.readCheckpoint=()=>new Promise((resolve,reject)=>{
      const request=indexedDB.open("id-player-progress",1);
      request.onerror=()=>reject(request.error);
      request.onsuccess=()=>{
        const db=request.result;
        const tx=db.transaction("working","readonly");
        const read=tx.objectStore("working").get(["device","pacifism","fixture"]);
        tx.oncomplete=()=>{db.close();resolve(read.result?.copy?.payload);};
        tx.onabort=()=>{db.close();reject(tx.error);};
      };
    });
  });
  await page.waitForFunction(()=>document.querySelector("#auto-note").textContent==="Cached locally");
  assert.equal(await page.locator("#auto-resume").isDisabled(),true);
  assert.equal(await page.evaluate(()=>{window.progressTest.changed();return document.querySelector("#auto-note").textContent;}),"Saving on device…");
  await page.waitForFunction(()=>
    document.querySelector("#auto-note").textContent==="Cached locally" &&
    !document.querySelector("#auto-resume").disabled);
  const firstPayload=await page.evaluate(()=>window.readCheckpoint());
  assert.equal(JSON.parse(JSON.parse(firstPayload).state).frame,0,"first checkpoint is durable");
  await page.evaluate(()=>{
    window.statusChanges=[];
    const note=document.querySelector("#auto-note");
    // Count text transitions, not replacement of a text node with the
    // same words. Inspect each added node so a short-lived label is not
    // lost if Chromium delivers several mutations in one observation.
    let previous=note.textContent;
    new MutationObserver(records=>{
      for (const record of records) {
        for (const added of record.addedNodes) {
          const next=added.textContent;
          if (next!==previous) window.statusChanges.push(next);
          previous=next;
        }
      }
    }).observe(note,{childList:true,subtree:true});
  });
  for (const frame of [1,2,3]) {
    await page.evaluate(frame=>{window.frame=frame;window.progressTest.changed(true);},frame);
    const deadline=Date.now()+6000;
    let actual;
    do {
      const payload=await page.evaluate(()=>window.readCheckpoint());
      actual=payload && JSON.parse(JSON.parse(payload).state).frame;
      if (actual===frame) break;
      await delay(35);
    } while (Date.now()<deadline);
    assert.equal(actual,frame,"expected committed frame "+frame);
  }
  assert.deepEqual(await page.evaluate(()=>window.statusChanges),[],"live ticks must not flash the save indicator");
  assert.equal(await note.textContent(),"Cached locally");

  // The stale tab must still surface a real write failure immediately.
  await page.evaluate(()=>new Promise((resolve,reject)=>{
    const req=indexedDB.open("id-player-progress",1);
    req.onsuccess=()=>{
      const db=req.result, tx=db.transaction("working","readwrite"), store=tx.objectStore("working");
      const key=["device","pacifism","fixture"], read=store.get(key);
      read.onsuccess=()=>store.put({...read.result,revision:"another-tab"},key);
      tx.oncomplete=()=>{db.close();resolve();};
      tx.onabort=()=>{db.close();reject(tx.error);};
    };
  }));
  await page.evaluate(()=>{window.frame=4;window.progressTest.changed(true);window.progressTest.flush();});
  await page.waitForFunction(()=>document.querySelector("#auto-note").textContent.includes("Another tab changed"));
  const last=await page.evaluate(()=>window.readCheckpoint());
  assert.equal(JSON.parse(JSON.parse(last).state).frame,3);
  console.log("Verified first save, three live commits without flicker, and real conflict reporting");
} finally { await browser.close(); }
