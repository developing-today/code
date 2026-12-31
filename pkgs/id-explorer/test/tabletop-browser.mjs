// Real public guest binaries, local UI under test. Never write to the public service.
import {chromium} from "playwright-core";
import {existsSync} from "node:fs";
import assert from "node:assert/strict";
import {pegJumps,bridgeLayout,laserPlan,matchingTiles,mixedTrait,setCards} from "../player/club/grid-canvas.mjs";
const origin="https://id-launchpad.developing-today.workers.dev";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try{
  const mobile={width:360,height:720},wide={width:1152,height:800};
  const page=await browser.newPage({viewport:mobile,hasTouch:true,serviceWorkers:"block"});
  const errors=[],failures=[];
  page.on("pageerror",e=>errors.push(e.message));
  page.setDefaultTimeout(5500);
  let localMirrorLoaded=false;
  await page.route("**/*",route=>{
    const req=route.request(),url=new URL(req.url());
    if(req.method()!=="GET")return route.abort();
    const path=url.pathname.slice("/try/".length);
    if(url.origin===origin&&path==="player/apps/mirror-lasers-web.wasm"&&process.env.MIRROR_LASERS_WASM){
      localMirrorLoaded=true;
      return route.fulfill({path:process.env.MIRROR_LASERS_WASM,contentType:"application/wasm"});
    }
    if(url.origin===origin && /^player\/(?:club\/)?[a-z0-9-]+\.(?:mjs|css)$/.test(path) && existsSync(path)){
      return route.fulfill({path,contentType:path.endsWith(".css")?"text/css":"text/javascript"});
    }
    return route.continue();
  });
  const deck=page.locator("#surface .puzzle-table");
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
    assert.ok(box.width>=240 && box.x>=-1 && box.x+box.width<=width+1 && box.y>=-1 && box.y+box.height<=height+1,JSON.stringify(box));
    const tools=await deck.locator(".deck-tools, .puzzle-deck-tools").boundingBox();
    assert.ok(tools.x>=box.x+box.width-1 || tools.y>=box.y+box.height-1,JSON.stringify({box,tools}));
    assert.ok(await deck.evaluate(d=>d.scrollWidth<=d.clientWidth+2),"deck must not overflow");
  }
  for(const id of ["peg-solitaire","hashi-bridges","mirror-lasers","mahjong-solitaire","set-daily"]){
    try{
      await resize(mobile);
      await page.goto(origin+"/try/player/?app="+id,{waitUntil:"domcontentloaded",timeout:25000});
      await deck.waitFor({timeout:9000});
      await expectBoard();
      const first=await record();
      assert.equal(first.app_id||first.app_result.app_id,id);
      if(id==="peg-solitaire"){
        const jumps=pegJumps(first.board);
        assert.equal(jumps.length,first.jumps);
        await swipe(...jumps[0]);
        assert.equal((await record()).pegs,31);
        await button("Undo").tap();
        assert.equal((await record()).pegs,32);
        await button("Hint").tap();
        await cell(jumps[0][1]).tap();
        assert.equal((await record()).pegs,31);
        await resize(wide);
        await button("Centre start").click();
        await cell(10).focus();await page.keyboard.press("Enter");
        await page.keyboard.press("ArrowDown");await page.keyboard.press("ArrowDown");
        await page.keyboard.press("Enter");
        assert.equal((await record()).moves,1);
        for(let i=0;i<32;i++){
          const r=await record(),choices=pegJumps(r.board);
          assert.equal(choices.length,r.jumps);
          if(r.over)break;
          await drag(...choices[0]);
        }
        assert.ok((await record()).over);
      }else if(id==="hashi-bridges"){
        const [{start,end}]=bridgeLayout(first.numbers,first.bridges).edges;
        await cell(start).tap();await cell(end).tap();
        assert.equal((await record()).bridge_count,1);
        await swipe(end,start);
        assert.equal((await record()).bridge_count,2);
        assert.equal(await deck.locator(".table-lines line").count(),2);
        await resize(wide);
        await drag(start,end);
        assert.equal((await record()).bridge_count,0);
        await button("Undo").click();
        assert.equal((await record()).bridge_count,2);
        await button("New islands").click();
        assert.notEqual((await record()).puzzle,first.puzzle);
      }else if(id==="mirror-lasers"){
        const plan=laserPlan(first.cells);
        assert.ok(plan,"Opening must be solvable");
        if(process.env.MIRROR_LASERS_WASM){
          assert.ok(localMirrorLoaded,"Expected candidate WASM during guest verification");
          assert.equal(first.stage_count,12);
        }
        if(!first.stage_count){
          // Cached clients can still load the original one-board guest.
          await cell(2).tap();
          assert.notEqual((await record()).solved,first.solved);
          await resize(wide);
          await cell(2).focus();await page.keyboard.press("Enter");
          assert.equal((await record()).solved,first.solved);
        }else{
          const layouts=new Set(),lengths=[];
          for(let stage=0;stage<first.stage_count;stage++){
            if(stage===6)await resize(wide);
            const opening=await record();
            assert.equal(opening.tick,0);
            assert.ok(!opening.solved,"Stage "+opening.stage+" starts solved");
            assert.ok((await deck.innerText()).includes(opening.stage_name));
            layouts.add(opening.cells.map(t=>t>=5?"S":t>=3?"M":t).join(""));
            const path=laserPlan(opening.cells);
            assert.equal(await deck.getByRole("img",{name:/^Source at row .*pointing right/}).count(),1);
            assert.equal(await deck.getByRole("img",{name:/^Crystal at row .* (un)?lit$/}).count(),opening.cells.filter(t=>t===2).length);
            assert.ok(path?.length>0,"Unsolvable stage "+opening.stage);
            lengths.push(path.length);
            if(stage===0){
              await cell(path[0]).tap();
              await button("Restart").tap();
              assert.deepEqual((await record()).cells,opening.cells);
            }
            for(const [turn,index] of path.entries()){
              if(stage<6)await button("Hint").tap();
              else await button("Hint").click();
              assert.equal(await deck.locator(".table-hint").count(),1);
              assert.equal(await deck.locator(".table-hint").getAttribute("data-cell"),String(index));
              const coords="row "+(Math.floor(index/5)+1)+", column "+(index%5+1);
              assert.ok((await cell(index).getAttribute("aria-label")).includes(coords+", hinted turn"));
              assert.ok((await deck.getByRole("status").innerText()).includes(coords));
              assert.ok(await deck.locator(".puzzle-deck-tools").evaluate(el=>el.scrollHeight<=el.clientHeight+1));
              assert.equal((await record()).tick,turn);
              if(stage<6)await cell(index).tap();
              else if(turn%2===0){
                await cell(index).focus();
                await page.keyboard.press("Tab");
                await page.keyboard.press("Shift+Tab");
                assert.ok(await cell(index).evaluate(el=>el===document.activeElement&&el.matches(":focus-visible")));
                await page.keyboard.press("Enter");
              }
              else await cell(index).click();
              const next=await record();
              assert.equal(next.tick,turn+1);
              assert.equal(next.solved,turn+1===path.length);
              assert.equal(await deck.locator(".crystal-lit").count(),next.lit.length);
              const drawn=await deck.locator(".table-lines line").count();
              assert.ok(drawn>0,"Expected lit beam on stage "+opening.stage);
            }
            assert.equal((await record()).app_result.outcome,"solved");
            const advance=button(opening.stage===opening.stage_count?"First stage":"Next stage");
            if(stage<6)await advance.tap();
            else await advance.click();
          }
          assert.equal(layouts.size,first.stage_count);
          assert.deepEqual((await record()).cells,first.cells);
          await button("Previous").click();
          assert.notEqual((await record()).stage,first.stage);
          assert.ok(Math.max(...lengths)>=4);
          console.log("PASS",layouts.size,"different layouts, shortest paths",lengths.join(","));
        }
      }else if(id==="mahjong-solitaire"){
        assert.equal(await deck.locator(".tile-pile button").count(),144);
        const a=first.tiles.find(t=>first.tiles.some(s=>matchingTiles(s,t)));
        const b=first.tiles.find(t=>matchingTiles(a,t));
        const box=await cell(a.id).boundingBox();
        assert.ok(box.width>=43&&box.height>=43,JSON.stringify(box));
        await button("Hint").tap();
        assert.equal(await deck.locator(".tile-mark").count(),2);
        await cell(a.id).tap();await cell(b.id).tap();
        assert.equal((await record()).left,142);
        await button("Undo").tap();
        await resize(wide);
        await deck.locator('[data-mini="'+a.id+'"]').click();
        await cell(b.id).focus();await page.keyboard.press("Enter");
        assert.equal((await record()).left,142);
      }else if(id==="set-daily"){
        const cards=setCards(first.cards),sets=[];
        for(let i=0;i<12;i++)for(let j=i+1;j<12;j++)for(let k=j+1;k<12;k++){
          if(!mixedTrait([cards[i],cards[j],cards[k]]))sets.push([i,j,k]);
        }
        assert.equal(sets.length,6);
        await button("Hint").tap();
        assert.equal((await record()).hints,1);
        for(const i of sets[0])await cell(i).tap();
        assert.equal((await record()).found.length,1);
        await resize(wide);
        await page.locator("#surface").focus();
        for(const trio of sets.slice(1))for(const i of trio)await page.keyboard.press(cards[i].label);
        assert.ok((await record()).solved);
      }
      await expectBoard();
      await resize({width:780,height:390});
      await expectBoard();
      assert.deepEqual(errors,[]);
      console.log("PASS",id,"mobile + desktop");
    }catch(e){
      console.error("FAIL",id,e.stack,errors.splice(0),(await page.locator("#records").textContent().catch(()=>"")).slice(0,450));
      failures.push(id);
    }
  }
  assert.deepEqual(failures,[]);
}finally{await browser.close()}
