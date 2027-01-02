import assert from "node:assert/strict";

// Oracles use the Roc guest's own committed records and original text grid.
// The painted board alone must never be able to satisfy an input check.
export async function checkRetro(page,base) {
  const records=async()=>JSON.parse(await page.textContent("#records"));
  const tap=key=>page.tap('#keys [data-key="'+key+'"]');
  const art=page.locator("#surface canvas.atlas-art");
  const open=async(id,clock=true)=>{
    await page.goto(base+"?app="+id+"&seed=0");
    const scene=id==="cloud-cobbler" ? "svg.sky-scene" : "canvas.atlas-art";
    await page.waitForSelector('body[data-state="ready"] #surface '+scene);
    if (clock) {
      assert.equal((await records()).ticks,0,id+" idle before start");
      assert.match(await page.textContent("#pause"),/Start|Resume/,id+" manual mode");
    }
  };
  const courtTap=async(i,j)=>{
    const rect=await art.boundingBox();
    const u=Math.min(rect.width/480,rect.height/288);
    await art.tap({position:{
      x:rect.width/2+u*(10+(i+.5)*11.5-240),
      y:rect.height/2+u*(36+(j+.5)*12-144),
    }});
  };
  const textGrid=async()=>page.textContent("#surface .plain-pre");

  await open("bricks");
  await courtTap(4,14);
  const brickGrid=(await textGrid()).split("\n").filter(row=>/^[ \[\]=o-]{40}$/.test(row));
  assert.equal(brickGrid.length,20);
  assert.equal(brickGrid[19].indexOf("-"),1);
  await page.tap("#step");
  assert.equal((await records()).ticks,1);
  await page.tap("#pause");
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).ticks>1);
  await page.tap("#pause");
  assert.match(await page.textContent("#pause"),/Resume/);

  await open("paddle-ball");
  await courtTap(5,2);
  await courtTap(32,18);
  const grid=(await textGrid()).split("\n").filter(row=>/^[ #:O]{40}$/.test(row));
  assert.equal(grid.length,20);
  assert.equal(grid[0][1],"#");
  assert.equal(grid[19][38],"#");

  await open("light-trails");
  for (const n of [3,2,4]) {
    await tap("players "+n);
    assert.equal((await records()).riders,n);
  }
  await tap("f");
  await page.press("#surface","ArrowRight");
  await page.tap("#step");
  const race=(await textGrid()).split("\n");
  assert.equal(race[3][19],"C");
  assert.equal(race[18][21],"D");

  await open("trio-drop");
  await tap("x");
  assert.equal((await textGrid()).match(/#/g)?.length,3);

  await open("asteroids",false);
  // Without any input the guest moves its rocks. The original turn-based
  // behavior (or a canvas-only animation) would leave records unchanged.
  const first=await records();
  await page.waitForFunction(t=>JSON.parse(document.querySelector("#records").textContent).ticks>=t+3,first.ticks);
  assert.notDeepEqual((await records()).asteroids,first.asteroids);
  await page.tap("#pause");
  const stopped=await records();
  await page.waitForTimeout(150);
  assert.deepEqual(await records(),stopped,"simulator paused");
  await page.tap("#step");
  assert.equal((await records()).ticks,stopped.ticks+1);
  await page.tap("#pause");

  // Read the exact shot before any future RAF/clock can advance it.
  const fired=await page.evaluate(()=>{
    const click=key=>[...document.querySelectorAll("#keys button")].find(b=>b.dataset.key===key).click();
    click("restart");
    for (let i=0;i<4;i++) click("ArrowRight");
    click(" ");
    return JSON.parse(document.querySelector("#records").textContent);
  });
  assert.equal(fired.angle,4);
  assert.equal(fired.score,0,"a trigger pull alone earns nothing");
  assert.equal(fired.shots.length,1);
  assert.ok(fired.shots[0][3]>0 && fired.shots[0][2]===0,"southbound shot");
  await page.keyboard.down("ArrowUp");
  await page.waitForFunction(y=>{
    const s=JSON.parse(document.querySelector("#records").textContent);
    return s.ship_y!==y && s.ship_vy>0;
  },fired.ship_y);
  await page.keyboard.up("ArrowUp");
  await page.keyboard.down("a");
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).angle!==3);
  await page.keyboard.up("a");

  // Held fingers are sampled independently. Use real mobile pointer
  // capture to ensure the primary finger does not block a second control.
  await tap("restart");
  // Real touch streams exercise the press and release handlers. Headless
  // browsers do not always generate the native contextmenu, so also send
  // a cancelable one explicitly and observe its default action.
  const touch=await page.context().newCDPSession(page);
  await page.evaluate(()=>{
    const pad=document.querySelector("#keys");
    pad.addEventListener("touchstart",e=>{
      pad.dataset.touchClaimed=String(e.defaultPrevented);
    },{passive:true});
  });
  try {
    const touchPoints=[];
    for(const [i,key] of ["ArrowUp"," "].entries()){
      const box=await page.locator('#keys [data-key="'+key+'"]').boundingBox();
      touchPoints.push({x:box.x+box.width/2,y:box.y+box.height/2,id:i+1});
      await touch.send("Input.dispatchTouchEvent",{type:"touchStart",touchPoints});
    }
    await page.waitForFunction(()=>{
      const s=JSON.parse(document.querySelector("#records").textContent);
      return s.ship_vx>0 && s.shots.length>0 && document.querySelectorAll("#keys [data-held]").length===2;
    });
    const started=await records();
    await page.waitForTimeout(850);
    assert.ok((await records()).ticks>started.ticks,"time advances through a long press");
    const held=await page.evaluate(()=>{
      const pad=document.querySelector("#keys");
      const menu=el=>el.dispatchEvent(new MouseEvent("contextmenu",{bubbles:true,cancelable:true}));
      const link=document.createElement("a");
      link.href="#help";
      pad.append(link);
      const linkMenu=menu(link);
      link.remove();
      const buttons=[...pad.querySelectorAll("button[data-held]")];
      return {linkMenu,claimed:pad.dataset.touchClaimed,
        controls:buttons.map(b=>[menu(b),b.hasAttribute("title"),getComputedStyle(b).userSelect])};
    });
    assert.deepEqual(held,{linkMenu:true,claimed:"true",controls:[[false,false,"none"],[false,false,"none"]]});
    console.log("Verified long press without a menu, simultaneous holds and normal link menus");
    await touch.send("Input.dispatchTouchEvent",{type:"touchEnd",touchPoints:[]});
    await page.waitForFunction(()=>!document.querySelector("#keys [data-held]"));
  } finally {
    await touch.detach();
  }
  await page.keyboard.press("p");
  assert.match(await page.textContent("#pause"),/Resume/);
  await tap("restart");
  assert.equal((await records()).score,0);
  assert.match(await page.textContent("#pause"),/Pause/);
  console.log("Verified live Roc steering, directional fire, thrust, clock, pause and two touch controls");
  const originalSize=page.viewportSize();
  try {
    await page.setViewportSize({width:760,height:296});
    await page.waitForFunction(()=>innerHeight===296);
    await page.evaluate(()=>window.scrollTo(0,0));
    for (const el of [art, ...await page.locator("#keys button").all()]) {
      const rect=await el.boundingBox();
      assert.ok(rect && rect.height>=44 && rect.x>=0 && rect.y>=0 &&
        rect.x+rect.width<=761 && rect.y+rect.height<=297,
        "Landscape arena and controls must fit with the Android toolbar: "+JSON.stringify(rect));
    }
  } finally {
    await page.setViewportSize(originalSize);
  }
  await open("space-invaders");
  const x=(await records()).ship_x;
  await tap("a");
  assert.equal((await records()).ship_x,x-1);

  // Oracle: the actual guest climbs diagonally in fractional cells and
  // starts its own clock, independent of the browser's click synthesis.
  await open("pacifism");
  const fingers=await page.context().newCDPSession(page);
  const dispatch=(type,...touchPoints)=>fingers.send("Input.dispatchTouchEvent",{type,touchPoints});
  const center=async(selector,id)=>{
    const b=await page.locator(selector).boundingBox();
    return {x:b.x+b.width/2,y:b.y+b.height/2,id};
  };
  const settle=async()=>{
    const a=await records();
    await page.waitForTimeout(130);
    const b=await records();
    assert.deepEqual([a.px,a.py],[b.px,b.py],"no movement after releasing the last input");
  };
  try {
    const left=await center('#keys [data-key="a"]',1);
    const up=await center('#keys [data-key="w"]',2);
    await dispatch("touchStart",left);
    await dispatch("touchStart",left,up);
    await page.waitForFunction(()=>{
      const s=JSON.parse(document.querySelector("#records").textContent);
      return s.px<950 && s.py<975 && document.querySelectorAll(".direction-pad [data-held]").length===2;
    });
    await dispatch("touchCancel");
    await settle();
    assert.ok((await records()).ticks>0,"the first movement starts the clock");
    assert.equal(await page.locator("#keys [data-held]").count(),0);
    await tap("restart");

    // A real drag crosses the first golden gate. Returning the stick to
    // center must stop motion even while the finger stays on the glass.
    const origin=await center(".thumbstick",3);
    await dispatch("touchStart",origin);
    await dispatch("touchMove",{...origin,x:origin.x+66});
    await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).kills>=4);
    await dispatch("touchMove",origin);
    await settle();
    const crossed=await records();
    assert.ok(crossed.px>=1440 && crossed.score>0 && crossed.phase==="playing");
    await dispatch("touchMove",{...origin,x:origin.x-45,y:origin.y+45});
    await page.waitForFunction(x=>{
      const s=JSON.parse(document.querySelector("#records").textContent);
      return s.px<x && s.py>1000;
    },crossed.px);
    await dispatch("touchEnd");
    await settle();
    assert.equal(await page.locator(".thumbstick[data-held]").count(),0);
    await tap("restart");

    // A keyboard release on another element, a blur, or a pause must not
    // leave a control running. Independent keys survive a single release.
    await page.focus("#surface");
    await page.keyboard.down("ArrowLeft");
    await page.keyboard.down("s");
    await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).py>1050);
    await page.keyboard.up("s");
    const released=await records();
    await page.waitForFunction(x=>JSON.parse(document.querySelector("#records").textContent).px<x,released.px);
    assert.equal((await records()).py,released.py);
    await page.tap("#pause");
    await page.keyboard.up("ArrowLeft");
    assert.equal(await page.locator(".direction-pad [data-held]").count(),0);
    await settle();
    const saved=await records();
    await page.tap("#save-local");
    await page.waitForFunction(()=>!document.querySelector("#load-local").disabled);
    await tap("restart");
    await page.tap("#load-local");
    await page.waitForFunction(()=>document.querySelector("#progress-note").textContent.includes("restored"));
    assert.deepEqual(await records(),saved,"the checkpoint kept the exact sub-cell position");
    await page.tap("#pause");
    await page.focus("#surface");
    await page.keyboard.down("ArrowRight");
    await page.waitForFunction(x=>JSON.parse(document.querySelector("#records").textContent).px>x,saved.px);
    await page.keyboard.up("ArrowRight");
    await page.tap("#pause");
    await page.setViewportSize({width:760,height:296});
    await page.evaluate(()=>window.scrollTo(0,0));
    await page.waitForFunction(()=>innerHeight===296);
    for (const el of [art,page.locator(".thumbstick"),...await page.locator(".direction-pad button").all()]) {
      const box=await el.boundingBox();
      assert.ok(box && box.height>=44 && box.x>=0 && box.y>=0 &&
        box.x+box.width<=761 && box.y+box.height<=297,"Flight controls fit "+JSON.stringify(box));
    }
  } finally {
    await fingers.detach();
    await page.setViewportSize(originalSize);
  }
  console.log("Verified Pacifism analog drag, gate score, diagonals, release, pause and rotation");

  await open("cloud-cobbler",false);
  for (const key of ["stitch","east","east","east"]) await tap(key);
  assert.equal((await records()).phase,"complete");

  await open("orbit",false);
  await tap("right-fire");
  assert.equal((await records()).score,10);

  await open("chip8",false);
  await tap("frame");
  const vm=await records();
  assert.equal(vm.v[0],5);
  assert.equal(vm.lit_pixels,12);
  console.log("Retro controls OK · ten cabinets, native taps, clocks and four riders");
}
