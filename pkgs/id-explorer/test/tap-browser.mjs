import assert from "node:assert/strict";

export const TAP_CASES = [
  ["morris-mill", [[240,136,"dsx"]]],
  ["lantern-boxes", [[110,89,"ddx"]]],
  ["pairs-parlor", [[288,143,"ddsx"]]],
  ["fleet-five", [[150,213,"dx"],[150,262,"x"]]],
  ["pig-picnic", [[240,103,"x"]]],
  ["shutter-nine", [[96,75,"dx"]]],
  ["summit-dice", [[182,39,"a"],[298,39,"d"]]],
];

// Replay the same deal with ordinary pad presses. Both the visible cursor
// and the guest's records have to agree, including after a second tap.
export async function checkTap(page,base) {
  const board=page.locator("#surface canvas.club-art.selectable");
  async function open(id) {
    await page.goto(base+"?app="+id+"&seed=0");
    await page.waitForSelector('body[data-state="ready"]');
    await board.waitFor({state:"visible"});
  }
  async function tap(x,y) {
    const position=await board.evaluate((el,[x,y])=>{
      const r=el.getBoundingClientRect();
      const scale=Math.min(r.width/480,r.height/288);
      return {x:r.width/2+(x-240)*scale,y:r.height/2+(y-144)*scale};
    },[x,y]);
    await board.tap({position});
  }
  const state=async()=>({
    view:await page.textContent("#surface"),
    records:JSON.parse(await page.textContent("#records"))
  });
  for(const [id,steps] of TAP_CASES) {
    await open(id);
    let before=await state();
    await tap(12,14);
    assert.deepEqual(await state(),before,id+" background tap");
    const frames=[];
    for(const [x,y] of steps) {
      await tap(x,y);
      const frame=await state();
      assert.notEqual(frame.view,before.view,id+" tap should change the guest view");
      assert.equal(frame.records.app_result.app_id,id);
      frames.push(frame);
      before=frame;
    }
    await open(id);
    for(const [i,[,,keys]] of steps.entries()) {
      for(const key of keys) await page.tap('#keys [data-key="'+key+'"]');
      assert.deepEqual(await state(),frames[i],id+" tap vs "+keys);
    }
  }
  await checkOtterCosts(page,base);
  console.log("Club board taps match the pad for stones, edges, cards, holds and rolls");
}

export async function checkOtterCosts(page,base) {
  await page.goto(base+"?app=glimmer-otter&seed=0");
  await page.waitForSelector('body[data-state="ready"]');
  const press = name => page.getByText(name,{exact:true}).tap();
  const stick = page.getByText("Pad: Stick",{exact:true});
  const switched = await stick.isVisible();
  if (switched) await stick.tap();
  await press("East");
  await press("Hint up to 25 pts");
  const surface = page.locator("#surface");
  assert.match(await surface.innerText(),/Hint: nearest pearl.*0 pts paid, no debt, 2 left/);
  await press("Undo");
  const undo = /Undo \(0 pts off restored score, 25 cap, no debt, 19 left\)/;
  assert.match(await surface.innerText(),undo);
  await page.reload();
  await page.waitForSelector('body[data-state="ready"]');
  assert.match(await surface.innerText(),undo);
  if (switched) await page.getByText("Pad: D-pad",{exact:true}).tap();
}
