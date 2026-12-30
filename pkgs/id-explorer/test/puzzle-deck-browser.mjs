// Real public guest binaries, local UI under test. Never write to the public service.
import {chromium} from "playwright-core";
import {existsSync} from "node:fs";
import assert from "node:assert/strict";
import {prismHints,trafficMoves} from "../player/club/grid-canvas.mjs";
const origin="https://id-launchpad.developing-today.workers.dev";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try{
  const mobile={width:360,height:720},wide={width:1152,height:800};
  const page=await browser.newPage({viewport:mobile,hasTouch:true,serviceWorkers:"block"});
  const errors=[],failures=[];
  page.on("pageerror",e=>errors.push(e.message));
  page.setDefaultTimeout(5500);
  await page.route("**/*",route=>{
    const req=route.request(),url=new URL(req.url());
    if(req.method()!=="GET")return route.abort();
    const path=url.pathname.slice("/try/".length);
    if(url.origin===origin && /^player\/(?:club\/)?[a-z0-9-]+\.(?:mjs|css)$/.test(path) && existsSync(path)){
      return route.fulfill({path,contentType:path.endsWith(".css")?"text/css":"text/javascript"});
    }
    return route.continue();
  });
  const deck=page.locator("#surface .puzzle-deck");
  const cell=i=>deck.locator('[data-cell="'+i+'"]');
  const button=name=>deck.getByRole("button",{name,exact:true});
  const record=async()=>JSON.parse(await page.locator("#records").textContent());
  const resize=async viewport=>{
    await page.setViewportSize(viewport);
    await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))));
  };
  const center=async i=>{
    const box=await cell(i).boundingBox();
    return [box.x+box.width/2,box.y+box.height/2];
  };
  async function drag(i,j){
    await page.mouse.move(...await center(i));
    await page.mouse.down();
    await page.mouse.move(...await center(j),{steps:4});
    await page.mouse.up();
  }
  const touch=await page.context().newCDPSession(page);
  async function swipe(a,b){
    const [x,y]=await center(a),[u,v]=await center(b);
    const trace=(type,t)=>touch.send("Input.dispatchTouchEvent",{type,
      touchPoints:type==="touchEnd"?[]:[{x:x+(u-x)*t,y:y+(v-y)*t}]});
    await trace("touchStart",0);
    await trace("touchMove",0.5);
    await trace("touchMove",1);
    await trace("touchEnd",1);
  }
  async function expectBoard(){
    const box=await deck.locator(".deck-grid").boundingBox();
    const {width,height}=page.viewportSize();
    assert.ok(box.width>=270 && box.x>=-1 && box.x+box.width<=width+1 && box.y>=-1 && box.y+box.height<=height+1,JSON.stringify(box));
    assert.ok(await deck.evaluate(d=>d.scrollWidth<=d.clientWidth+2),"deck must not overflow");
  }
  for(const id of ["traffic-jam","word-search","prism-match","hex-minesweeper","mastermind","pair-paths"]){
    try{
      await resize(mobile);
      await page.goto(origin+"/try/player/?app="+id,{waitUntil:"domcontentloaded",timeout:25000});
      await deck.waitFor({timeout:13000});
      await expectBoard();
      const first=await record();
      assert.equal(first.app_id,id);
      if(id==="traffic-jam"){
        const car=first.cars.find(c=>trafficMoves(first.rows,c).size);
        const index=car.row*6+car.col;
        const [end]=trafficMoves(first.rows,car).keys();
        await cell(index).tap();
        await cell(end).tap();
        assert.equal((await record()).moves,1);
        await button("Undo").tap();
        assert.deepEqual((await record()).rows,first.rows);
        await swipe(index,end);
        assert.equal((await record()).moves,1);
        await button("Undo").tap();
        await resize(wide);
        await drag(index,end);
        assert.equal((await record()).moves,1);
      }else if(id==="word-search"){
        for(const [k,{cells}] of first.placements.entries()){
          if(k===0){
            await cell(cells.at(-1)).tap();
            await cell(cells[0]).tap();
          }else if(k===1){
            await swipe(cells[0],cells.at(-1));
            await resize(wide);
          }else await drag(cells[0],cells.at(-1));
          assert.equal((await record()).found.length,k+1);
        }
        assert.ok((await record()).won);
      }else if(id==="prism-match"){
        const pairs=prismHints(first.board_checkpoint.split(":").at(-1));
        assert.equal(pairs.length,first.legal_moves);
        const [a,b]=pairs[0];
        await button("Hint").tap();
        assert.equal(await deck.locator(".deck-picked").count(),2);
        await cell(a).tap();
        await cell(b).tap();
        const result=await record();
        assert.ok(result.score>0);
        await button("Undo").tap();
        await resize(wide);
        await cell(a).focus();
        await page.keyboard.press("Enter");
        await page.keyboard.press(b===a+1?"ArrowRight":"ArrowDown");
        await page.keyboard.press("Enter");
        assert.equal((await record()).score,result.score);
      }else if(id==="hex-minesweeper"){
        await button("Flag").tap();
        await cell(0).tap();
        assert.equal((await record()).board[0][0],"F");
        await button("Flag").tap();
        await resize(wide);
        await cell(0).click({button:"right"});
        assert.equal((await record()).board[0][0],"#");
        await cell(0).focus();
        await page.keyboard.press("Enter");
        assert.ok((await record()).revealed>0);
      }else if(id==="mastermind"){
        for(const peg of "ROYG")await deck.locator('button[data-peg="'+peg+'"]').tap();
        await button("Check guess").tap();
        assert.deepEqual((await record()).guesses,["ROYG"]);
        if((await record()).app_result.outcome==="won")await button("Try again").tap();
        await resize(wide);
        await page.locator("#surface").focus();
        await page.keyboard.type("bopr");
        await page.keyboard.press("Enter");
        assert.equal((await record()).guesses.at(-1),"BOPR");
      }else if(id==="pair-paths"){
        const board=first.grid.join(""),n=first.size;
        const step=i=>[i+n,i-n,i+1,i-1].find(j=>board[j]==="."&&Math.abs(i%n-j%n)<=1);
        const a=[...board].findIndex((c,i)=>/[A-Z]/.test(c)&&step(i)!=null),b=step(a);
        await cell(a).tap();
        await cell(b).tap();
        assert.ok((await record()).moves>0);
        assert.equal(await deck.locator(".deck-join").count(),2);
        await button("Restart").tap();
        await swipe(a,b);
        assert.equal(await deck.locator(".deck-join").count(),2);
        await button("Restart").tap();
        await resize(wide);
        await drag(a,b);
        assert.equal(await deck.locator(".deck-join").count(),2);
      }
      await expectBoard();
      await resize({width:780,height:390});
      await expectBoard();
      assert.deepEqual(errors,[]);
      console.log("PASS",id,"mobile + desktop");
    }catch(e){
      console.error("FAIL",id,e.stack,errors.splice(0),(await page.locator("#records").textContent().catch(()=>"")).slice(0,850));
      failures.push(id);
    }
  }
  assert.deepEqual(failures,[]);
}finally{await browser.close()}
