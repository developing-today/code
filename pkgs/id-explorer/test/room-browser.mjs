// Stage the released tic-tac-toe binary and Iroh worker first. Real browser
// peers, an isolated Launchpad account and no production publications.
import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { readFile } from "node:fs/promises";
import { worker, signIn, origin } from "./launchpad-fixture.mjs";
import { roomPath } from "../src/room-directory.mjs";

test("Mobile public room hosts, joins, withdraws and exchanges turns", {timeout:120000}, async t=>{
  const catalog=JSON.parse(await readFile("built/try/player/catalog.json","utf8"));
  const {version}=catalog.find(app=>app.id==="tic-tac-toe");
  assert.ok(version);
  const mf=await worker(t);
  const {cookie}=await signIn(mf);
  const visitor="https://visitor.test";
  const remote=await worker(t,null,{origin,fetch:async req=>{
    assert.equal(new URL(req.url).origin,origin);
    assert.equal(req.headers.get("cookie"),null);
    assert.equal(req.headers.get("authorization"),null);
    const response=await mf.dispatchFetch(req.url);
    return new Response(await response.text(),{status:response.status,headers:{"content-type":"application/json"}});
  }});
  const browser=await chromium.launch();
  t.after(()=>browser.close());
  const list=async()=> (await (await mf.dispatchFetch(origin+roomPath+"?game=tic-tac-toe&version="+encodeURIComponent(version))).json()).rooms;
  async function player(signedIn) {
    const site=signedIn?origin:visitor;
    const page=await browser.newPage({viewport:{width:360,height:780},hasTouch:true});
    page.setDefaultTimeout(48000);
    page.on("pageerror",e=>console.error(e.message));
    if(signedIn) {
      const [name,value]=cookie.split("=");
      await page.context().addCookies([{name,value,url:origin,secure:true,httpOnly:true}]);
    }
    await page.context().route(site+"/**", async route=>{
      const req=route.request(),path=new URL(req.url()).pathname;
      // A previous deployment is still in cache under the unversioned URLs.
      if (["peers","iroh-worker","iroh-relays"].some(name=>path==="/try/player/club/"+name+".mjs") &&
          !new URL(req.url()).search)
        return route.fulfill({contentType:"text/javascript",body:'throw Error("stale peer module");'});
      if(path===roomPath){
        const response=await (signedIn?mf:remote).dispatchFetch(req.url(),{method:req.method(),headers:await req.allHeaders(),body:req.postData()??undefined});
        return route.fulfill({status:response.status,contentType:"application/json",body:await response.text()});
      }
      if(path==="/") return route.fulfill({contentType:"text/html",body:
        '<meta name="viewport" content="width=device-width,initial-scale=1"><link rel="stylesheet" href="/try/player/club/pair.css"><body data-launchpad><div id="hint"></div></body>'});
      if(!/^\/try\/player\/((club|apps)\/)?[a-z-]+\.(mjs|css|wasm)$/.test(path))return route.abort();
      return route.fulfill({body:await readFile("built"+path),contentType:path.endsWith("wasm")?"application/wasm":path.endsWith("css")?"text/css":"text/javascript"});
    });
    await page.goto(site+"/");
    await page.evaluate(async version=>{
      const {installPair}=await import("/try/player/club/pair.mjs");
      const {WebWasmApp}=await import("/try/player/runtime.mjs");
      const bytes=new Uint8Array(await (await fetch("/try/player/apps/tic-tac-toe-web.wasm")).arrayBuffer());
      window.pair=installPair({id:"tic-tac-toe",version,name:()=>"Private nickname",
        instantiate:()=>WebWasmApp.instantiate(bytes,1),busy:()=>false,paint(){},
        swap(app){window.game=app;return ()=>{window.game=null;};}});
    },version);
    await page.locator("#pair-box > summary").tap();
    await page.locator("#pair-rooms summary").tap();
    return page;
  }
  const host=await player(true),guest=await player(false);
  assert.deepEqual(await list(),[]);
  await host.locator("#pair-host").tap();
  await host.locator("#pair-url").waitFor();
  assert.deepEqual(await list(),[]);
  await host.locator("#pair-leave").tap();
  await host.locator("#pair-publish").tap();
  await host.locator("#pair-note").filter({hasText:"Public seat open"}).waitFor();
  assert.equal((await list()).length,1);
  await guest.locator("#pair-refresh").tap();
  await guest.locator("#pair-rooms select").selectOption(origin);
  await guest.locator("#pair-seat-0").waitFor();
  assert.equal(await guest.locator("#pair-publish").isVisible(),false);
  await guest.locator("#pair-seat-0").tap();
  for(const p of [host,guest]){
    await p.waitForFunction(()=>window.pair.live);
    assert.match(await p.locator("#pair-box > summary").textContent(),/Guest/);
    assert.ok(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  }
  await host.evaluate(()=>window.pair.input("0"));
  await guest.waitForFunction(()=>window.game.records().plays===1);
  await guest.evaluate(()=>window.pair.input("1"));
  await host.waitForFunction(()=>window.game.records().plays===2);
  await guest.waitForFunction(()=>window.game.records().plays===2);
  assert.equal(await host.evaluate(()=>window.game.snapshot()),await guest.evaluate(()=>window.game.snapshot()));
  assert.deepEqual(await list(),[]);
  await host.locator("#pair-leave").tap();
  await guest.waitForFunction(()=>!window.pair.live);
});
