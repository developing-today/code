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
  assert.equal((await textGrid()).split("\n")[20].indexOf("-"),1);
  await page.tap("#step");
  assert.equal((await records()).ticks,1);
  await page.tap("#pause");
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).ticks>1);
  await page.tap("#pause");
  assert.match(await page.textContent("#pause"),/Resume/);

  await open("paddle-ball");
  await courtTap(5,2);
  await courtTap(32,18);
  const grid=(await textGrid()).split("\n");
  assert.equal(grid[1][1],"#");
  assert.equal(grid[20][38],"#");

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

  await open("asteroids");
  await tap(" ");
  assert.equal((await records()).score,20);
  await tap("restart");
  assert.equal((await records()).score,0);

  await open("space-invaders");
  const x=(await records()).ship_x;
  await tap("a");
  assert.equal((await records()).ship_x,x-1);

  await open("pacifism");
  await tap("d");
  assert.equal((await records()).px,1100);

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
