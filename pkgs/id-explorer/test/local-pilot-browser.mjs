// Exercise the real staged HTML, picker, private IndexedDB and Pacifism Wasm.
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { join } from 'node:path';

const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
const root='http://127.0.0.1:4173';
const page=await browser.newPage({viewport:{width:375,height:772},hasTouch:true,isMobile:true});
const errors=[], requests=[];
page.setDefaultTimeout(14000);
page.on('pageerror',err=>errors.push(err.message));
await page.route('**/*',async route=>{
  const url=new URL(route.request().url());
  if(url.origin!==root)return route.abort();
  requests.push(url.href);
  if(url.pathname==='/try/player/'){
    const response=await route.fetch();
    return route.fulfill({response,body:(await response.text()).replace('<body','<body data-launchpad')});
  }
  if(route.request().method()!=='GET')return route.fulfill({status:404,body:'{}'});
  return route.continue();
});
try {
  const game=root+'/try/player/?app=pacifism';
  await page.goto(game);
  await page.locator('#mySprites:enabled').waitFor();
  await page.evaluate(async()=>{
    const request=indexedDB.open('id.sprite-studio',1);
    request.onupgradeneeded=()=>request.result.createObjectStore('drawings',{keyPath:'name'});
    const db=await new Promise((ok,fail)=>{request.onsuccess=()=>ok(request.result);request.onerror=()=>fail(request.error);});
    const tx=db.transaction('drawings','readwrite');
    const name='user/private-farm/chimney';
    tx.objectStore('drawings').add({name,artwork:{name,slot:'custom',width:36,height:32,
      frames:[{ms:100,pixels:Array(36*32).fill('#ffc94c')}]}});
    await new Promise((ok,fail)=>{tx.oncomplete=ok;tx.onabort=fail;});
    db.close();
    sessionStorage.setItem('id.studio.pilot.v1',name);
  });
  await page.goto(game+'&seed=123#localSprite');
  const modal=page.locator('dialog.id-skins');
  const card=modal.locator('.skin-card[title="user/private-farm/chimney"]');
  await modal.locator('.skin-use:enabled').waitFor();
  assert.equal(await card.getAttribute('aria-pressed'),'true');
  assert.ok(await page.evaluate(()=>document.querySelector('dialog.id-skins').scrollWidth<=innerWidth));
  if(process.env.FLEET_OUTPUT_DIR)await page.screenshot({path:join(process.env.FLEET_OUTPUT_DIR,'pilot-picker.jpg')});
  await modal.locator('.skin-use').tap();
  await modal.waitFor({state:'hidden'});
  const installed=await page.evaluate(()=>JSON.parse(localStorage.getItem('id.skins.v1.pacifism/pilot')));
  assert.equal(installed.source,'device');
  assert.equal(installed.name,'user/private-farm/chimney');
  await page.reload();
  await page.locator('#mySprites:enabled').tap();
  await card.locator('.skin-badge').waitFor();
  await card.tap();
  await modal.locator('.skin-use').tap();
  await modal.waitFor({state:'hidden'});
  assert.ok(!requests.some(url=>/private-farm|chimney/.test(url)));
  assert.deepEqual(errors,[]);
  console.log('Verified local sprite handoff, dense custom pilot in Roc, saved selection, reopen and privacy');
} catch(error) {
  console.error('Pilot picker',errors,(await page.locator('body').innerText()).slice(-1700));
  if(process.env.FLEET_OUTPUT_DIR)await page.screenshot({path:join(process.env.FLEET_OUTPUT_DIR,'pilot-failure.jpg')});
  throw error;
} finally {await browser.close();}
